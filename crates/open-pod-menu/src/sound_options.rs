// SPDX-License-Identifier: GPL-3.0-or-later
//! The options menu's sound and intro: the music's and the effects' volumes, stereo, Dolby and the
//! intro at start. Without music the music button stays hidden.
//!
//! ```text
//!  music (3), effects (4) ──▶ the chosen volume: box 13, − 20, + 19
//!  stereo (16), intro (6): a picture per value of their variable, 0 or 10; a click flips it
//!  Dolby: on (14) and off (15), one checked
//! ```

use open_pod_formats::menu::OptionKind;

use crate::choice::{Dolby, Intro, MAX_VOLUME, MusicPlayer, Stereo};
use crate::edit::{self, Edit, Ending, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::handlers::{Flow, HIDDEN, SELECTABLE};

const OP_MUSIC: u16 = 202;
const OP_SOUND_FX: u16 = 203;
const OP_MANAGE_PLAY: u16 = 204;
const OP_MANAGE_NOPLAY: u16 = 205;
const OP_VOLUME: u16 = 207;
const OP_DOLBY_ON: u16 = 208;
const OP_DOLBY_OFF: u16 = 209;
const OP_MANAGE_NORMAL_STEREO: u16 = 210;
const OP_MANAGE_REVERSE_STEREO: u16 = 211;
const OP_VOLUME_PLUS: u16 = 214;
const OP_VOLUME_MOINS: u16 = 215;

/// The functions run here.
pub(crate) const FUNCTIONS: [u16; 11] = [
    OP_MUSIC,
    OP_SOUND_FX,
    OP_MANAGE_PLAY,
    OP_MANAGE_NOPLAY,
    OP_VOLUME,
    OP_DOLBY_ON,
    OP_DOLBY_OFF,
    OP_MANAGE_NORMAL_STEREO,
    OP_MANAGE_REVERSE_STEREO,
    OP_VOLUME_PLUS,
    OP_VOLUME_MOINS,
];

/// Menu 10's options.
mod options {
    pub(super) const BALANCE: usize = 2;
    pub(super) const MUSIC: usize = 3;
    pub(super) const EFFECTS: usize = 4;
    pub(super) const CONTROLS: usize = 5;
    pub(super) const VOLUME: usize = 13;
    pub(super) const DOLBY_ON: usize = 14;
    pub(super) const DOLBY_OFF: usize = 15;
    pub(super) const STEREO: usize = 16;
    pub(super) const LOUDER: usize = 19;
    pub(super) const SOFTER: usize = 20;
}

/// The volume the box and its steps stand for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ChosenVolume {
    /// 0, as the game starts.
    #[default]
    Music,
    Effects,
}

/// The stereo button's variable and the intro's.
const STEREO_VARIABLE: usize = 42;
const INTRO_VARIABLE: usize = 43;
/// Their values: the first picture (reversed stereo, the intro shown), the second.
const FIRST: i32 = 0;
const SECOND: i32 = 10;

impl FrontEnd {
    pub(crate) fn run_sound_options(&mut self, function: u16) -> Option<Flow> {
        let sound = &mut self.settings.sound;
        match function {
            OP_MUSIC => self.show_volume(ChosenVolume::Music),
            OP_SOUND_FX => self.show_volume(ChosenVolume::Effects),
            OP_VOLUME => {
                self.type_volume();
                return Some(Flow::Handled);
            }
            // A step of the chosen volume, within 0–100.
            OP_VOLUME_PLUS => {
                let volume = self.chosen_volume_mut();
                *volume = (*volume + 1).min(MAX_VOLUME);
            }
            OP_VOLUME_MOINS => {
                let volume = self.chosen_volume_mut();
                *volume = volume.saturating_sub(1);
            }
            OP_DOLBY_ON => sound.dolby = Dolby::On,
            OP_DOLBY_OFF => sound.dolby = Dolby::Off,
            OP_MANAGE_NORMAL_STEREO => sound.stereo = Stereo::Normal,
            OP_MANAGE_REVERSE_STEREO => sound.stereo = Stereo::Reversed,
            OP_MANAGE_PLAY => self.settings.intro = Intro::Skipped,
            OP_MANAGE_NOPLAY => self.settings.intro = Intro::Shown,
            _ => return None,
        }
        self.show_sound();
        Some(Flow::Handled)
    }

    /// `INIT_MENU_OPTIONS`'s sound part: without music its button is hidden and the links pass it;
    /// the volume hidden until chosen.
    pub(crate) fn init_sound_options(&mut self) {
        let (music, below) = match self.settings.sound.music {
            MusicPlayer::Present => (SELECTABLE, options::MUSIC),
            MusicPlayer::Absent => (HIDDEN, options::EFFECTS),
        };
        self.set_state(options::MUSIC, music);
        self.set_state(options::EFFECTS, SELECTABLE);
        self.option_mut(options::BALANCE).links.down = below as i16;
        self.option_mut(options::CONTROLS).links.up = below as i16;
        for option in [options::VOLUME, options::LOUDER, options::SOFTER] {
            self.set_state(option, HIDDEN);
        }
        self.set_state(options::STEREO, SELECTABLE);
        self.show_sound();
    }

    /// `OP_MUSIC`, `OP_SOUND_FX`: the volume chosen, its box and buttons, linked in.
    fn show_volume(&mut self, chosen: ChosenVolume) {
        self.chosen_volume = chosen;
        for option in [options::VOLUME, options::LOUDER, options::SOFTER] {
            self.set_state(option, SELECTABLE);
        }
        self.option_mut(options::EFFECTS).links.right = options::VOLUME as i16;
        self.option_mut(options::CONTROLS).links.right = options::SOFTER as i16;
        self.option_mut(options::DOLBY_ON).links.left = options::VOLUME as i16;
        self.option_mut(options::STEREO).links.left = options::LOUDER as i16;
    }

    fn chosen_volume_mut(&mut self) -> &mut u8 {
        let sound = &mut self.settings.sound;
        match self.chosen_volume {
            ChosenVolume::Music => &mut sound.music_volume,
            ChosenVolume::Effects => &mut sound.effects_volume,
        }
    }

    /// The settings as the menu shows them: the chosen volume's text, Dolby's boxes, the pictures'
    /// variables.
    fn show_sound(&mut self) {
        let sound = self.settings.sound;
        let volume = *self.chosen_volume_mut();
        if let OptionKind::EditBox(edit) = &mut self.option_mut(options::VOLUME).kind {
            edit.text = volume.to_string();
        }
        for (option, on) in [
            (options::DOLBY_ON, sound.dolby == Dolby::On),
            (options::DOLBY_OFF, sound.dolby == Dolby::Off),
        ] {
            if let OptionKind::CheckBox { checked, .. } = &mut self.option_mut(option).kind {
                *checked = on;
            }
        }
        self.poly[STEREO_VARIABLE] = match sound.stereo {
            Stereo::Reversed => FIRST,
            Stereo::Normal => SECOND,
        };
        self.poly[INTRO_VARIABLE] = match self.settings.intro {
            Intro::Shown => FIRST,
            Intro::Skipped => SECOND,
        };
    }

    /// `OP_VOLUME`: digits, starting from the volume.
    fn type_volume(&mut self) {
        let OptionKind::EditBox(box_text) = &self.option(options::VOLUME).kind else {
            return;
        };
        let (text, length) = (box_text.text.clone(), box_text.length);
        self.start_typing(Edit::new(
            options::VOLUME,
            Purpose::Volume,
            text.clone(),
            text,
            usize::try_from(length).unwrap_or(1),
            Filter::Digits,
        ));
    }

    /// A typed volume is taken if 0–100, by the chosen volume *(port: the game's goes to every
    /// volume whose button shows, the music's with the effects')*.
    pub(crate) fn typed_volume(&mut self, edit: &Edit, ending: Ending) {
        if ending == Ending::Kept
            && let Ok(volume) = u8::try_from(edit::number(&edit.text))
            && volume <= MAX_VOLUME
        {
            *self.chosen_volume_mut() = volume;
        }
        self.show_sound();
    }
}
