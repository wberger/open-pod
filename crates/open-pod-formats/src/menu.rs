// SPDX-License-Identifier: GPL-3.0-or-later
//! `BETAMNU.BIN`: the menu definitions.
//! ```text
//! int32 pauseMenu, exitMenu, size
//! menu[]                      until `size` bytes are read
//!   0x000 char[64] name
//!   0x044 i16 id, i16 init function
//!   0x048 int32 previous, background, option count
//!   0x054 runtime option pointers
//!   0x374 option[count]       0xFC bytes each; 0x1BC in the first release
//! ```

use open_pod_pbdf::{Reader, c_string};

use crate::{FormatError, Result};

/// Where the option count ends; the runtime bytes follow.
const MENU_FIELDS: usize = 0x54;
/// The option count.
const COUNT_FIELD: usize = MENU_FIELDS - 4;
/// One option.
const OPTION_SIZE: usize = 0xFC;
/// The label's characters.
const LABEL_SIZE: usize = 65;
/// Per-type data words.
const TYPE_WORDS: usize = 0x84 / 4;
/// An edit box's text starts at this word of the type data.
const EDIT_TEXT_WORD: usize = 4;
/// An edit box's text buffer.
const EDIT_TEXT_SIZE: usize = 32;
/// A poly button has at most this many values.
const POLY_VALUES: usize = 10;

/// The whole file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuFile {
    /// The menu a race pauses into.
    pub pause_menu: i32,
    /// The menu Escape opens from the main menu.
    pub exit_menu: i32,
    /// The menus in file order.
    pub menus: Vec<Menu>,
}

impl MenuFile {
    /// A menu by its id.
    #[must_use]
    pub fn menu(&self, id: i32) -> Option<&Menu> {
        self.menus.iter().find(|menu| i32::from(menu.id) == id)
    }
}

/// A screen of options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    /// Its French name, such as "Menu racine".
    pub name: String,
    /// Its id.
    pub id: i16,
    /// The function run when it is entered; `None` when negative.
    pub init: Option<u16>,
    /// The menu Back returns to.
    pub previous: i32,
    /// The background image's sprite id.
    pub background: i32,
    /// Its options.
    pub options: Vec<MenuOption>,
}

/// A picture id that shows nothing.
pub const NO_IMAGE: i32 = -1;

/// The menus' screen width, in pixels.
pub const SCREEN_WIDTH: i32 = 640;
/// The menus' screen height, in pixels.
pub const SCREEN_HEIGHT: i32 = 480;

/// A rectangle on the 640×480 screen, edges inclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// Top edge.
    pub top: i32,
    /// Bottom edge.
    pub bottom: i32,
    /// Left edge.
    pub left: i32,
    /// Right edge.
    pub right: i32,
}

/// How a label sits in its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// 5 pixels from the left edge.
    Left,
    /// Centred.
    Centre,
    /// 5 pixels from the right edge.
    Right,
}

/// An option's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    /// The text.
    pub text: String,
    /// Its alignment.
    pub align: Align,
    /// The size shift: 0 full size, 1 half.
    pub size: u8,
    /// The font, by its place in `FNT_MENU.BP3`.
    pub font: u8,
}

/// The neighbours focus moves to: option indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Links {
    /// Up.
    pub up: i16,
    /// Down.
    pub down: i16,
    /// Left.
    pub left: i16,
    /// Right.
    pub right: i16,
}

/// An entry of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuOption {
    /// Its frame: where it is drawn and hit by the mouse.
    pub frame: Frame,
    /// Its text.
    pub label: Label,
    /// The sound played when it is activated; −1 for none.
    pub activate_sound: i32,
    /// Its neighbours.
    pub links: Links,
    /// The function run when it is activated.
    pub activate: u16,
    /// Held down, it repeats.
    pub repeats: bool,
    /// −1 hidden, −2 shown only, 0 disabled, ≥ 1 selectable.
    pub state: i32,
    /// What it is.
    pub kind: OptionKind,
}

/// The option types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionKind {
    /// 0: a text.
    Text,
    /// 1: a text that opens a menu.
    SubMenu {
        /// The menu.
        menu: i32,
    },
    /// 4: a picture that is checked or not.
    CheckBox {
        /// Checked.
        checked: bool,
        /// The pictures.
        images: [i32; 2],
    },
    /// 7: a text box.
    EditBox(EditText),
    /// 9: a picture: off, on, pushed.
    Image {
        /// The pictures; [`NO_IMAGE`] for none.
        images: [i32; 3],
    },
    /// 10: the picture of a variable's value.
    Poly(Poly),
    /// 11: a picture that opens a menu.
    SubMenuImage {
        /// Unlit and lit pictures.
        images: [i32; 2],
        /// The menu.
        menu: i32,
    },
    /// 12: a text box on a picture.
    ImageEditBox {
        /// The text.
        text: EditText,
        /// The pictures.
        images: [i32; 2],
        /// Set: the second picture shows.
        set: bool,
    },
    /// 13: a text box of several lines.
    MultiLineEditBox,
}

/// The text of an edit box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditText {
    /// The longest text.
    pub length: i32,
    /// Where the cursor stands; −1 for none.
    pub cursor: i32,
    /// The text.
    pub text: String,
}

/// A poly button: a picture and a function for each value of a variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Poly {
    /// The variable (Syroot's `PolyVarId`).
    pub variable: i32,
    /// The values, the picture and the function of each.
    pub values: Vec<PolyValue>,
    /// The picture until a value matches.
    pub default_image: i32,
}

/// A value of a poly button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolyValue {
    /// The value.
    pub value: i32,
    /// Its picture.
    pub image: i32,
    /// The function activating runs at this value.
    pub function: u16,
}

/// The releases' menu headers differ in their runtime part: room for the most options a menu has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Release {
    /// The first release: 16 tracks.
    First,
    /// The Gold edition: 32 tracks.
    Gold,
}

impl Release {
    const ALL: [Self; 2] = [Self::Gold, Self::First];

    /// The menu header, runtime part included.
    const fn header(self) -> usize {
        match self {
            Self::First => 0x1BC,
            Self::Gold => 0x374,
        }
    }

    /// The release whose header size walks the menus exactly to `end`: the file does not say.
    fn of(bytes: &[u8], start: usize, end: usize) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|release| walks_to(bytes, start, end, release.header()))
            .ok_or_else(|| FormatError::invalid("menu layout", end - start))
    }
}

/// Whether menus of `header` bytes, each followed by its options, end exactly at `end`.
fn walks_to(bytes: &[u8], mut at: usize, end: usize, header: usize) -> bool {
    while at < end {
        let Some(count) = bytes
            .get(at + COUNT_FIELD..at + MENU_FIELDS)
            .map(|word| i32::from_le_bytes(word.try_into().expect("4 bytes")))
            .and_then(|count| usize::try_from(count).ok())
        else {
            return false;
        };
        at += header + count * OPTION_SIZE;
    }
    at == end
}

/// Parses the file.
pub fn parse(bytes: &[u8]) -> Result<MenuFile> {
    let mut r = Reader::new(bytes);
    let pause_menu = r.i32()?;
    let exit_menu = r.i32()?;
    let size = usize::try_from(r.i32()?).map_err(|_| FormatError::invalid("menu size", -1))?;
    let end = r.position() + size;
    let header = Release::of(bytes, r.position(), end)?.header();

    let mut menus = Vec::new();
    while r.position() < end {
        menus.push(menu(&mut r, header)?);
    }
    Ok(MenuFile {
        pause_menu,
        exit_menu,
        menus,
    })
}

fn menu(r: &mut Reader<'_>, header: usize) -> Result<Menu> {
    let start = r.position();
    let name = r.fixed_string(0x40)?;
    r.skip(4)?;
    let id = r.i16()?;
    let init = u16::try_from(r.i16()?).ok();
    let previous = r.i32()?;
    let background = r.i32()?;
    let count = r.count(OPTION_SIZE)?;
    r.skip(header - MENU_FIELDS)?;
    debug_assert_eq!(r.position(), start + header);

    let options = (0..count).map(|_| option(r)).collect::<Result<_>>()?;
    Ok(Menu {
        name,
        id,
        init,
        previous,
        background,
        options,
    })
}

fn option(r: &mut Reader<'_>) -> Result<MenuOption> {
    let frame = Frame {
        top: r.i32()?,
        bottom: r.i32()?,
        left: r.i32()?,
        right: r.i32()?,
    };
    let text = r.fixed_string(LABEL_SIZE)?;
    let align = match r.u8()? {
        0 => Align::Left,
        1 => Align::Centre,
        2 => Align::Right,
        other => return Err(FormatError::invalid("label alignment", other)),
    };
    let label = Label {
        text,
        align,
        size: r.u8()?,
        font: r.u8()?,
    };
    let _select_sound = r.i32()?;
    let activate_sound = r.i32()?;
    r.skip(4)?;
    let links = Links {
        up: r.i16()?,
        down: r.i16()?,
        left: r.i16()?,
        right: r.i16()?,
    };
    let activate = r.u16()?;
    r.skip(2)?;
    let repeats = r.i32()? != 0;
    let state = r.i32()?;
    let kind_number = r.i32()?;

    let data = r.take(TYPE_WORDS * 4)?;
    let word = |i: usize| i32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().expect("4 bytes"));
    let edit = || EditText {
        length: word(0),
        cursor: word(3),
        text: c_string(&data[EDIT_TEXT_WORD * 4..EDIT_TEXT_WORD * 4 + EDIT_TEXT_SIZE]),
    };
    let kind = match kind_number {
        0 => OptionKind::Text,
        1 => OptionKind::SubMenu { menu: word(0) },
        4 => OptionKind::CheckBox {
            checked: word(1) != 0,
            images: [word(2), word(3)],
        },
        7 => OptionKind::EditBox(edit()),
        9 => OptionKind::Image {
            images: [word(0), word(1), word(2)],
        },
        10 => {
            let count = usize::try_from(word(0))
                .ok()
                .filter(|&n| n <= POLY_VALUES)
                .ok_or_else(|| FormatError::invalid("poly value count", word(0)))?;
            OptionKind::Poly(Poly {
                variable: word(1),
                values: (0..count)
                    .map(|i| PolyValue {
                        value: word(2 + i),
                        image: word(2 + POLY_VALUES + i),
                        function: word(3 + 2 * POLY_VALUES + i) as u16,
                    })
                    .collect(),
                default_image: word(2 + 2 * POLY_VALUES),
            })
        }
        11 => OptionKind::SubMenuImage {
            images: [word(0), word(1)],
            menu: word(3),
        },
        12 => OptionKind::ImageEditBox {
            text: edit(),
            images: [word(12), word(13)],
            set: word(14) != 0,
        },
        13 => OptionKind::MultiLineEditBox,
        other => return Err(FormatError::invalid("option type", other)),
    };
    Ok(MenuOption {
        frame,
        label,
        activate_sound,
        links,
        activate,
        repeats,
        state,
        kind,
    })
}

#[cfg(test)]
mod tests {
    use open_pod_pbdf::Writer;

    use super::*;

    fn option(w: &mut Writer, kind: i32, data: &[i32]) {
        w.i32(10).i32(40).i32(20).i32(120);
        let mut label = b"Go".to_vec();
        label.resize(LABEL_SIZE, 0);
        w.bytes(&label).u8(1).u8(0).u8(2);
        w.i32(-1).i32(26).i32(0);
        w.u16(1).u16(2).u16(3).u16(999).u16(13).u16(0);
        w.i32(1).i32(1).i32(kind);
        let mut words = data.to_vec();
        words.resize(TYPE_WORDS, 0);
        for word in words {
            w.i32(word);
        }
    }

    /// A file of one menu, its header `header` bytes long.
    fn file(header: usize) -> Vec<u8> {
        let mut menu = Writer::new();
        let mut name = b"Menu racine".to_vec();
        name.resize(0x40, 0);
        menu.bytes(&name).i32(0).u16(0).u16(43).i32(0).i32(6).i32(2);
        menu.bytes(&vec![0; header - MENU_FIELDS]);
        option(&mut menu, 11, &[281, 42, 0, 16]);
        let mut poly = vec![2, 49, 0, 1];
        poly.resize(2 + POLY_VALUES, 0);
        poly.extend([360, 361]);
        poly.resize(2 + 2 * POLY_VALUES, 0);
        poly.extend([-1, 0, 49]);
        option(&mut menu, 10, &poly);
        let menu = menu.into_bytes();

        let mut w = Writer::new();
        w.i32(32).i32(1).i32(menu.len() as i32).bytes(&menu);
        w.into_bytes()
    }

    #[test]
    fn reads_menus_and_options() {
        let file = parse(&file(0x374)).unwrap();
        assert_eq!((file.pause_menu, file.exit_menu), (32, 1));
        let menu = file.menu(0).unwrap();
        assert_eq!(
            (menu.name.as_str(), menu.init, menu.background),
            ("Menu racine", Some(43), 6)
        );

        let one = &menu.options[0];
        assert_eq!(one.label.align, Align::Centre);
        assert_eq!(one.links.right, 999);
        assert_eq!(one.activate, 13);
        assert_eq!(
            one.kind,
            OptionKind::SubMenuImage {
                images: [281, 42],
                menu: 16
            }
        );

        let OptionKind::Poly(poly) = &menu.options[1].kind else {
            panic!("poly");
        };
        assert_eq!(poly.variable, 49);
        assert_eq!(
            poly.values[1],
            PolyValue {
                value: 1,
                image: 361,
                function: 49
            }
        );
        assert_eq!(poly.default_image, -1);
    }

    /// The first release, without the Gold edition's tracks: a shorter menu header.
    #[test]
    fn reads_the_first_release() {
        assert_eq!(parse(&file(0x1BC)).unwrap(), parse(&file(0x374)).unwrap());
    }
}
