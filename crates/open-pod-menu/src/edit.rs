// SPDX-License-Identifier: GPL-3.0-or-later
//! Typing into an edit box: the menu waits while the box takes keys. The text is the box's, the
//! cursor starts at its first character, and typing inserts, the text kept to the box's length.
//! Enter or a click keeps it, Escape drops it.

/// What may be typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filter {
    /// Letters, digits and the punctuation of the table.
    Text,
    /// Digits only.
    Digits,
}

/// What the text is for, once kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// A setup value, by its column (`AS_GERE_EDIT_BOX`).
    SetupValue(usize),
    /// A player's name (`OP_PLAYER_1`, `OP_PLAYER_2`).
    PlayerName(usize),
    /// A saved setup's name, by its slot (`AS_FILE_MANAGE`).
    SlotName(usize),
    /// A saved championship's name, by its slot (`SAUVE_CHAMPIONNAT`).
    ChampionshipName(usize),
    /// The effects' volume (`OP_VOLUME`).
    Volume,
    /// A lobby message, to nobody in split screen (`MJ_ENVOIE_MESSAGE`).
    Message,
    /// A network session's name (`MJ_CREATE_GAME`).
    SessionName,
    /// A lobby row's team word (`MJ_CHANGE_PASSWORD`).
    TeamWord(usize),
    /// The LAN's port (`MJ_CHANGE_SOCKET_NUMBER`).
    LanPort,
}

/// A key while typing (codes 0x100 and up).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKey {
    /// A character.
    Char(char),
    /// Delete the character at the cursor.
    Delete,
    /// Delete the one before.
    Backspace,
    /// Cursor left.
    Left,
    /// Cursor right.
    Right,
    /// Cursor to the start.
    Home,
    /// Cursor to the end.
    End,
    /// Keep the text.
    Enter,
    /// Drop it.
    Escape,
}

/// How typing ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    Kept,
    Dropped,
}

/// The table's punctuation: the same for both tables of the menus' boxes.
const PUNCTUATION: &str = " !\"$%&'()*+,-./<=>?";

/// A box being typed into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    /// The option.
    pub(crate) option: usize,
    pub(crate) purpose: Purpose,
    pub(crate) text: String,
    pub(crate) cursor: usize,
    /// The box's text before: shown again when typing ends.
    pub(crate) before: String,
    length: usize,
    filter: Filter,
}

impl Edit {
    pub(crate) fn new(
        option: usize,
        purpose: Purpose,
        text: String,
        before: String,
        length: usize,
        filter: Filter,
    ) -> Self {
        Self {
            option,
            purpose,
            text,
            cursor: 0,
            before,
            length: length.max(1),
            filter,
        }
    }

    /// Takes a key; `Some` when typing ends.
    pub(crate) fn key(&mut self, key: EditKey) -> Option<Ending> {
        match key {
            EditKey::Char(c) if self.allows(c) => {
                self.text.insert(self.cursor.min(self.text.len()), c);
                self.text.truncate(self.length);
                if self.cursor < self.length - 1 {
                    self.cursor += 1;
                }
            }
            EditKey::Char(_) => {}
            EditKey::Delete => {
                if self.cursor < self.text.len() {
                    self.text.remove(self.cursor);
                }
            }
            EditKey::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    if self.cursor < self.text.len() {
                        self.text.remove(self.cursor);
                    }
                }
            }
            EditKey::Left => self.cursor = self.cursor.saturating_sub(1),
            EditKey::Right => {
                if self.cursor + 1 < self.length && self.cursor < self.text.len() {
                    self.cursor += 1;
                }
            }
            EditKey::Home => self.cursor = 0,
            EditKey::End => self.cursor = self.text.len(),
            EditKey::Enter => return Some(Ending::Kept),
            EditKey::Escape => return Some(Ending::Dropped),
        }
        None
    }

    fn allows(&self, c: char) -> bool {
        match self.filter {
            Filter::Digits => c.is_ascii_digit(),
            Filter::Text => c.is_ascii_alphanumeric() || PUNCTUATION.contains(c),
        }
    }
}

/// `atoi`: the leading digits, 0 without any.
pub(crate) fn number(text: &str) -> i32 {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str, length: usize, filter: Filter) -> Edit {
        Edit::new(
            0,
            Purpose::SetupValue(0),
            text.into(),
            text.into(),
            length,
            filter,
        )
    }

    #[test]
    fn typing_inserts_at_the_cursor_within_the_length() {
        let mut e = edit("49", 3, Filter::Digits);
        for c in ['7', 'x', '1'] {
            e.key(EditKey::Char(c));
        }
        assert_eq!((e.text.as_str(), e.cursor), ("714", 2));
    }

    #[test]
    fn delete_backspace_and_ending() {
        let mut e = edit("ABC", 8, Filter::Text);
        e.key(EditKey::End);
        e.key(EditKey::Backspace);
        e.key(EditKey::Home);
        e.key(EditKey::Delete);
        assert_eq!(e.text, "B");
        assert_eq!(e.key(EditKey::Enter), Some(Ending::Kept));
        assert_eq!(e.key(EditKey::Escape), Some(Ending::Dropped));
    }

    #[test]
    fn numbers_read_like_atoi() {
        assert_eq!((number("042x"), number(""), number("100")), (42, 0, 100));
    }
}
