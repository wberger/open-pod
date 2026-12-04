// SPDX-License-Identifier: GPL-3.0-or-later
//! The network's menu timer: the lobby's countdown, from the car menu to the race, and from a
//! championship's standings to its next race.
//!
//! ```text
//!  51 CONTINUE, a race started ── armed
//!  24 cars:      starts at the countdown       ──▶ 26 setup: runs on; 0: the car shown races
//!  60 standings: the countdown + 60, not after  ──▶ 20 next track: runs on; 0: Continue in
//!                the last race                      60, then the next race
//! ```
//!
//! Shown in option 8, 28, 15 or 3, a second at a time. Each machine counts its own: the start waits
//! for every machine anyway.

use open_pod_formats::menu::OptionKind;

use crate::championship::{NEXT_TRACK, STANDINGS};
use crate::choice::Outcome;
use crate::front_end::FrontEnd;
use crate::handlers::{CARS, DISABLED, SETUP};

/// The timer's options: the car menu's text, the setup's, menu 20's and menu 60's boxes.
const CARS_TIMER: usize = 8;
const SETUP_TIMER: usize = 28;
const NEXT_TRACK_TIMER: usize = 3;
const STANDINGS_TIMER: usize = 15;
const SECOND_MS: u32 = 1000;
/// The standings give a minute more.
const STANDINGS_EXTRA_MS: u32 = 60 * SECOND_MS;

/// Where the timer stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Timer {
    #[default]
    Off,
    /// The next car menu starts it.
    Armed,
    Running {
        left_ms: u32,
        /// The menu it started in, which decides what 0 does.
        from: i32,
    },
}

impl FrontEnd {
    /// A race starts in a session: the next timer menu starts the timer.
    pub(crate) fn arm_timer(&mut self) {
        if self.networked() {
            self.net.room.timer = Timer::Armed;
        }
    }

    /// A timer menu opened in a session: the timer started, if armed, and shown. The last race's
    /// standings wait for Continue.
    pub(crate) fn show_timer(&mut self) {
        if !self.networked() {
            return;
        }
        let from = self.menu_id();
        let countdown_ms = u32::from(self.net.room.countdown) * SECOND_MS;
        let left_ms = match from {
            STANDINGS if self.championship.last_race() => return,
            STANDINGS => countdown_ms + STANDINGS_EXTRA_MS,
            _ => countdown_ms,
        };
        if self.net.room.timer == Timer::Armed {
            self.net.room.timer = Timer::Running { left_ms, from };
        }
        self.write_timer();
    }

    /// The timer stepped by a frame's time. At 0: from the cars, the car shown races; from the
    /// standings, Continue there, then the next race.
    pub(crate) fn step_timer(&mut self, elapsed_ms: u32) -> Option<Outcome> {
        let Timer::Running { left_ms, from } = self.net.room.timer else {
            return None;
        };
        let menu = self.menu_id();
        if ![CARS, SETUP, NEXT_TRACK, STANDINGS].contains(&menu) {
            return None;
        }
        let left_ms = left_ms.saturating_sub(elapsed_ms);
        if left_ms > 0 {
            self.net.room.timer = Timer::Running { left_ms, from };
            self.write_timer();
            return None;
        }
        self.net.room.timer = Timer::Off;
        self.editing = None;
        if from == STANDINGS {
            if menu == STANDINGS {
                self.next_race();
            }
            return Some(self.see_track());
        }
        if menu == SETUP {
            self.enter(CARS);
        }
        self.launch().map(|choice| Outcome::Race(Box::new(choice)))
    }

    /// The seconds left, rounded up, in the menu's timer option.
    pub(crate) fn write_timer(&mut self) {
        let Timer::Running { left_ms, .. } = self.net.room.timer else {
            return;
        };
        let seconds = left_ms.div_ceil(SECOND_MS).to_string();
        let option = match self.menu_id() {
            CARS => CARS_TIMER,
            SETUP => SETUP_TIMER,
            NEXT_TRACK => NEXT_TRACK_TIMER,
            STANDINGS => STANDINGS_TIMER,
            _ => return,
        };
        let option = self.option_mut(option);
        option.state = DISABLED;
        option.label.text.clone_from(&seconds);
        if let OptionKind::EditBox(text) = &mut option.kind {
            text.text = seconds;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front_end::MenuInput;
    use crate::lobby::options;
    use crate::navigation::tests::click;

    fn wait(fe: &mut FrontEnd, elapsed_ms: u32) -> Option<Outcome> {
        fe.update(&MenuInput {
            elapsed_ms,
            ..MenuInput::default()
        })
    }

    fn timer(fe: &FrontEnd) -> String {
        fe.option(CARS_TIMER).label.text.clone()
    }

    /// CONTINUE arms the countdown; the car menu shows it falling, and at 0 the car shown races,
    /// arming it for the standings. A code's budget is gone.
    #[test]
    fn the_countdown_launches_the_race() {
        let Some((mut host, _)) = crate::net_lobby::tests::session() else {
            return;
        };
        host.set_roster(&[(0, "Ann".into())]);
        click(&mut host, options::BOXES);
        click(&mut host, options::ADD);
        host.cheats.budget = 400;
        click(&mut host, options::CONTINUE);
        assert_eq!(host.menu_id(), CARS);
        assert_eq!(host.cheats.budget, crate::menu_codes::BUDGET);
        assert_eq!(host.option(CARS_TIMER).state, DISABLED);
        assert_eq!(timer(&host), "30");

        assert!(wait(&mut host, 29_500).is_none());
        assert_eq!(timer(&host), "1");
        assert!(matches!(wait(&mut host, 500), Some(Outcome::Race(_))));
        assert_eq!(host.net.room.timer, Timer::Armed);
    }
}
