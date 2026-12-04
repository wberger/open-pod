// SPDX-License-Identifier: GPL-3.0-or-later
//! Time Attack's ghost options on menu 18: the own ghost or the track's Top 5, and which of those
//! to race.
//!
//! ```text
//! ghosts ─ own view (FaJoueur) ⇄ Top 5 view: rank 1…5 chosen or not, a line each
//! ```
//!
//! The front end does no file work: the Top 5 view asks for the track's ghosts
//! ([`FrontEnd::ghost_list_wanted`]), and the game hands them in ([`FrontEnd::show_ghost_list`]).

use open_pod_formats::menu::{MenuOption, OptionKind};
use open_pod_formats::track::TrackDirection;
use open_pod_math::Fixed;

use crate::choice::{GhostChoice, GhostLine, OwnGhost};
use crate::front_end::FrontEnd;
use crate::handlers::{CHECKED, DISABLED, HIDDEN, SELECTABLE, SHOWN};
use crate::time_attack::TIME_ATTACK;

/// A track's ranks.
pub(crate) const RANKS: usize = 5;
/// The list's time: `hh:mm"ss'cc` without its hours.
const SECONDS_PER_HOUR: i64 = 3600;
const SECONDS_PER_MINUTE: i64 = 60;
const HUNDREDTHS: i64 = 100;
/// Between a line's time and its driver.
const GAP: &str = "  ";

/// Menu 18's ghost options.
pub(crate) mod options {
    /// The view: own ghost or Top 5, a check box (`TIME_ATTACK_GHOST_MODE`).
    pub(crate) const VIEW: usize = 5;
    pub(crate) const IMPORT: usize = 6;
    pub(crate) const EXPORT: usize = 7;
    /// The ranks' dark plates, buttons, lines (time and driver; best lap).
    pub(crate) const PLATES: [usize; super::RANKS] = [10, 12, 14, 16, 18];
    pub(crate) const RANKS: [usize; super::RANKS] = [11, 13, 15, 17, 19];
    pub(crate) const LINES: [usize; super::RANKS] = [20, 21, 22, 23, 24];
    pub(crate) const BEST_LAPS: [usize; super::RANKS] = [25, 26, 27, 28, 29];
}

/// The rank buttons' pictures, unchosen and chosen.
const RANK_PICTURES: [([i32; 2], i32); RANKS] = [
    ([0xC7, 0xC8], 0xC9),
    ([0xCA, 0xCB], 0xCC),
    ([0xCD, 0xCE], 0xCF),
    ([0xD0, 0xD1], 0xD2),
    ([0xD3, 0xD4], 0xD5),
];

/// The ghost view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GhostView {
    /// No ghost run.
    #[default]
    None,
    /// The session's own ghost.
    Own,
    /// The track's ranks.
    Top5,
}

/// What the ghost list's buttons ask the game to do with files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GhostTransfer {
    /// Import the track's pack from `Load\`.
    Import {
        /// The track's file stem.
        track: String,
        /// Its direction: mirrored packs are `<track>M.ght`.
        direction: TrackDirection,
        /// The chosen ranks with a ghost, from 1: with all five taken, these make room.
        replace: Vec<usize>,
    },
    /// Export these ranks, from 1, to `Export\`.
    Export {
        /// The track's file stem.
        track: String,
        /// Its direction.
        direction: TrackDirection,
        /// Its place in the track list, kept in the pack.
        track_index: usize,
        /// The chosen ranks with a ghost.
        ranks: Vec<usize>,
    },
}

/// The ghost options' state.
#[derive(Clone, Debug)]
pub(crate) struct GhostMenu {
    pub(crate) view: GhostView,
    pub(crate) own: OwnGhost,
    /// Chosen ranks, and those with a ghost.
    chosen: [bool; RANKS],
    present: [bool; RANKS],
    /// The track whose ghosts the list waits for.
    wanted: Option<String>,
    /// The file work the buttons asked for.
    transfer: Option<GhostTransfer>,
}

impl Default for GhostMenu {
    fn default() -> Self {
        Self {
            view: GhostView::None,
            own: OwnGhost::First,
            chosen: [false; RANKS],
            present: [false; RANKS],
            wanted: None,
            transfer: None,
        }
    }
}

/// The list's time of a run: `mm"ss'cc`, hundredths cut.
fn list_time(time: Fixed) -> String {
    let time = time.max(Fixed::ZERO);
    let seconds = i64::from(time.to_int());
    let fraction = i64::from(time.raw() - Fixed::from_int(time.to_int()).raw());
    let hundredths = (fraction * HUNDREDTHS) >> Fixed::FRAC_BITS;
    let minutes = seconds % SECONDS_PER_HOUR / SECONDS_PER_MINUTE;
    format!(
        "{minutes:02}\"{:02}'{hundredths:02}",
        seconds % SECONDS_PER_MINUTE
    )
}

/// A ghost rank taken into the race or left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Chosen,
    Dropped,
}

impl FrontEnd {
    /// The track whose ghosts the Top 5 view waits for, once.
    pub fn ghost_list_wanted(&mut self) -> Option<String> {
        self.ghosts.wanted.take()
    }

    /// The import or export the buttons asked for, once. After an import the list asks for
    /// the track's ghosts again.
    pub fn ghost_transfer_wanted(&mut self) -> Option<GhostTransfer> {
        self.ghosts.transfer.take()
    }

    /// The track's ghosts by rank: a line each; a rank without one is unchosen.
    pub fn show_ghost_list(&mut self, lines: [Option<GhostLine>; RANKS]) {
        for (rank, line) in lines.into_iter().enumerate() {
            let (text, best) = line.as_ref().map_or_else(Default::default, |line| {
                let text = format!("{}{GAP}{}", list_time(line.total), line.name);
                (text, list_time(line.best_lap))
            });
            let menu = self.menu_mut(TIME_ATTACK);
            menu.options[options::LINES[rank]].label.text = text;
            menu.options[options::BEST_LAPS[rank]].label.text = best;
            self.ghosts.present[rank] = line.is_some();
            if line.is_none() && self.ghosts.chosen[rank] {
                self.choose_rank(rank, Pick::Dropped);
            }
        }
        self.show_export();
    }

    /// The run of a session's own ghost was kept as it.
    pub fn own_ghost_kept(&mut self) {
        self.ghosts.own = OwnGhost::Kept;
    }

    /// An option of menu 18, whichever menu is shown.
    fn attack_option(&mut self, option: usize) -> &mut MenuOption {
        &mut self.menu_mut(TIME_ATTACK).options[option]
    }

    /// The ghosts the run races.
    pub(crate) fn ghost_choice(&self) -> GhostChoice {
        match self.ghosts.view {
            GhostView::None => GhostChoice::None,
            GhostView::Own => GhostChoice::Own(self.ghosts.own),
            GhostView::Top5 => GhostChoice::Ranks(
                (0..RANKS)
                    .filter(|&k| self.ghosts.chosen[k] && self.ghosts.present[k])
                    .map(|k| k + 1)
                    .collect(),
            ),
        }
    }

    /// No ghosts: view, list and its buttons hidden.
    pub(crate) fn hide_ghosts(&mut self) {
        self.ghosts.view = GhostView::None;
        let menu = self.menu_mut(TIME_ATTACK);
        for option in [options::IMPORT, options::EXPORT]
            .into_iter()
            .chain(options::PLATES)
            .chain(options::RANKS)
            .chain(options::LINES)
            .chain(options::BEST_LAPS)
        {
            menu.options[option].state = HIDDEN;
        }
    }

    /// The ghost run chosen: the view button, and the own view at first.
    pub(crate) fn offer_ghosts(&mut self) {
        self.attack_option(options::VIEW).state = CHECKED;
        if self.ghosts.view == GhostView::None {
            self.show_own_ghost();
        }
    }

    /// Another run chosen: no view button, no ghosts.
    pub(crate) fn withdraw_ghosts(&mut self) {
        self.attack_option(options::VIEW).state = HIDDEN;
        self.hide_ghosts();
    }

    /// The own view: the list goes; a new own ghost.
    fn show_own_ghost(&mut self) {
        self.hide_ghosts();
        self.ghosts.view = GhostView::Own;
        self.ghosts.own = OwnGhost::First;
        self.set_view_box();
    }

    /// The Top 5 view: the track's ghosts asked for, plates, buttons and lines.
    fn show_top_5(&mut self) {
        self.ghosts.view = GhostView::Top5;
        self.ghosts.wanted = Some(self.catalog.tracks[self.track].file.clone());
        let menu = self.menu_mut(TIME_ATTACK);
        for k in 0..RANKS {
            menu.options[options::PLATES[k]].state = DISABLED;
            menu.options[options::RANKS[k]].state = SELECTABLE;
            menu.options[options::LINES[k]].state = SHOWN;
            menu.options[options::BEST_LAPS[k]].state = SHOWN;
        }
        menu.options[options::IMPORT].state = CHECKED;
        self.show_export();
        self.set_view_box();
    }

    /// Export with a chosen ghost only.
    fn show_export(&mut self) {
        if self.ghosts.view != GhostView::Top5 {
            return;
        }
        let any = (0..RANKS).any(|k| self.ghosts.chosen[k] && self.ghosts.present[k]);
        self.attack_option(options::EXPORT).state = if any { CHECKED } else { HIDDEN };
    }

    fn set_view_box(&mut self) {
        let top_5 = self.ghosts.view == GhostView::Top5;
        if let OptionKind::CheckBox { checked, .. } = &mut self.attack_option(options::VIEW).kind {
            *checked = top_5;
        }
    }

    /// `TIME_ATTACK_GHOST_MODE`: own ⇄ Top 5.
    pub(crate) fn switch_ghost_view(&mut self) {
        match self.ghosts.view {
            GhostView::Own => self.show_top_5(),
            GhostView::None | GhostView::Top5 => self.show_own_ghost(),
        }
    }

    /// `TIME_ATTACK_CHOIX_GHOST`: the focused rank chosen or not.
    pub(crate) fn toggle_rank(&mut self) {
        if let Some(rank) = options::RANKS.iter().position(|&o| o == self.focus) {
            let pick = if self.ghosts.chosen[rank] {
                Pick::Dropped
            } else {
                Pick::Chosen
            };
            self.choose_rank(rank, pick);
            self.show_export();
        }
    }

    fn choose_rank(&mut self, rank: usize, pick: Pick) {
        let chosen = pick == Pick::Chosen;
        self.ghosts.chosen[rank] = chosen;
        let (raised, picked) = RANK_PICTURES[rank];
        let pictures = if chosen { [picked; 2] } else { raised };
        if let OptionKind::Image { images } = &mut self.attack_option(options::RANKS[rank]).kind {
            images[1..].copy_from_slice(&pictures);
        }
    }

    /// `TIME_ATTACK_GHOST_LOAD`: the track's pack imported, then the list refreshed.
    pub(crate) fn import_ghosts(&mut self) {
        let track = self.catalog.tracks[self.track].file.clone();
        self.ghosts.wanted = Some(track.clone());
        let replace = self.chosen_ghosts();
        self.ghosts.transfer = Some(GhostTransfer::Import {
            track,
            direction: self.direction,
            replace,
        });
    }

    /// The chosen ranks with a ghost, from 1.
    fn chosen_ghosts(&self) -> Vec<usize> {
        (0..RANKS)
            .filter(|&k| self.ghosts.chosen[k] && self.ghosts.present[k])
            .map(|k| k + 1)
            .collect()
    }

    /// `TIME_ATTACK_GHOST_EXPORT`: the chosen ranks with a ghost; none, nothing.
    pub(crate) fn export_ghosts(&mut self) {
        let ranks = self.chosen_ghosts();
        if ranks.is_empty() {
            return;
        }
        self.ghosts.transfer = Some(GhostTransfer::Export {
            track: self.catalog.tracks[self.track].file.clone(),
            direction: self.direction,
            track_index: self.track,
            ranks,
        });
    }

    /// GO in the Top 5 view with no ghost chosen races the own ghost.
    pub(crate) fn settle_ghosts(&mut self) {
        let none = (0..RANKS).all(|k| !(self.ghosts.chosen[k] && self.ghosts.present[k]));
        if self.ghosts.view == GhostView::Top5 && none {
            self.show_own_ghost();
        }
    }

    /// Menu 18 opened again: the Top 5 view asks for the list anew.
    pub(crate) fn refresh_ghosts(&mut self) {
        if self.ghosts.view == GhostView::Top5 {
            self.ghosts.wanted = Some(self.catalog.tracks[self.track].file.clone());
        }
    }

    /// A new Time Attack: no ranks chosen.
    pub(crate) fn forget_ghosts(&mut self) {
        for rank in 0..RANKS {
            self.choose_rank(rank, Pick::Dropped);
        }
        self.ghosts.present = [false; RANKS];
        self.hide_ghosts();
        self.attack_option(options::VIEW).state = HIDDEN;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_times_read_minutes_seconds_hundredths() {
        let seconds = |s: f64| Fixed::from_raw((s * 65536.0) as i32);
        assert_eq!(list_time(seconds(130.25)), "02\"10'25");
        assert_eq!(list_time(seconds(3725.5)), "02\"05'50");
    }
}
