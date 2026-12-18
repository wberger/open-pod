// SPDX-License-Identifier: GPL-3.0-or-later
//! `--bench-net SCENE`: a network race without a network, for what its rollbacks cost. This
//! machine hosts; the other human's inputs come from here, a fixed number of ticks late, so every
//! run predicts, and resimulates, the same.
//!
//! ```text
//!  tick 100 about to run; the other human's inputs held up to, with the delay of 2:
//!   InTime  102   nothing predicted
//!   Wifi    97…102  in bursts, as from a wireless LAN saving power
//!   Worst   88    the 12 ticks predicted at most, each time wrong: resimulated every frame
//! ```

use std::io;
use std::net::{Ipv4Addr, SocketAddr};

use anyhow::{Context, Result};
use clap::ValueEnum;
use open_pod_data::{DirSource, GameData};
use open_pod_net::{Link, Message, Received, TickInput};
use open_pod_physics::Input;

use crate::net_race::{INPUT_DELAY_TICKS, LocalFrame, MAX_PREDICTION_TICKS, NetRace, Route};
use crate::net_start::{NetSeats, picks};
use crate::{RaceSetup, SPLIT_PLAYERS, look};

/// The other human, after this machine's.
const REMOTE: usize = 1;
/// The frames a wireless LAN saving power holds datagrams: a beacon's 100 ms.
const BURST: u32 = 6;
/// Nothing listens on the discard port: what this machine sends is lost.
const NOWHERE: (Ipv4Addr, u16) = (Ipv4Addr::LOCALHOST, 9);

/// When the other human's inputs come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum NetScene {
    /// In time: the race is kept every tick, never resimulated.
    InTime,
    /// In bursts, every 6th frame; the steering changes every 20 ticks.
    Wifi,
    /// As late as the race allows without waiting; the steering changes every tick.
    Worst,
}

impl NetScene {
    /// How many ticks of inputs are here when `tick` is about to run.
    fn held(self, tick: u32) -> u32 {
        let in_time = tick + INPUT_DELAY_TICKS + 1;
        match self {
            Self::InTime => in_time,
            Self::Wifi => in_time / BURST * BURST,
            Self::Worst => (tick + 1).saturating_sub(MAX_PREDICTION_TICKS),
        }
    }

    /// Ticks between the steering's changes.
    fn steady(self) -> u32 {
        match self {
            Self::InTime | Self::Wifi => 20,
            Self::Worst => 1,
        }
    }
}

/// The other human's input at `tick`: full throttle, weaving, each side held for `steady` ticks.
fn weave(tick: u32, steady: u32) -> TickInput {
    const SIDES: [Input; 3] = [Input::LEFT, Input::RIGHT, Input::NONE];
    let side = SIDES[(tick / steady) as usize % SIDES.len()];
    TickInput {
        flags: (Input::ACCELERATE | side).bits(),
        ..TickInput::NEUTRAL
    }
}

/// The race's seats: this machine hosts and drives the first of two humans, both in its car as
/// its file sets it up.
pub(crate) fn seats(setup: &RaceSetup, data: &GameData<DirSource>) -> Result<NetSeats> {
    let cars = data.cars(look::variant(setup.style))?;
    let entry = (cars.iter())
        .find(|car| car.id == setup.car)
        .with_context(|| format!("car {} not found", setup.car))?;
    let settings = data.load_car(entry)?.settings;

    let mut first = picks(setup).swap_remove(0);
    first.settings = settings;
    let racers = vec![first.clone(), first];
    Ok(NetSeats {
        slots: (0..racers.len() as u8).collect(),
        racers,
        mine: vec![0],
        route: Route::Host {
            drivers: vec![None, Some(SocketAddr::from(NOWHERE))],
        },
        pacers: 1,
    })
}

/// The other machine, played here.
pub(crate) struct Remote {
    scene: NetScene,
    /// Ticks between its steering's changes.
    steady: u32,
    link: Link,
    /// The ticks of inputs sent.
    sent: u32,
}

impl Remote {
    pub(crate) fn new(scene: NetScene) -> Result<Self> {
        Ok(Self {
            scene,
            steady: scene.steady(),
            link: Link::bind((Ipv4Addr::LOCALHOST, 0)).context("a loopback port")?,
            // The delay's ticks are neutral on every machine.
            sent: INPUT_DELAY_TICKS,
        })
    }

    /// The race's frame, with what came of the other human's inputs.
    pub(crate) fn frame(&mut self, race: &mut NetRace, local: LocalFrame<'_>) -> io::Result<()> {
        let tick = local.session.ticks;
        let mut received = self.inputs_to(self.scene.held(tick));
        // It holds what was sent to it, so only the newest inputs go out, as in a real race.
        let ticks = vec![tick; usize::from(SPLIT_PLAYERS)];
        received.push((SocketAddr::from(NOWHERE), Message::Held { ticks }));
        race.frame(&self.link, received, local)
    }

    /// The inputs not sent yet, up to the tick `held`.
    fn inputs_to(&mut self, held: u32) -> Vec<Received> {
        if held <= self.sent {
            return Vec::new();
        }
        let run = (self.sent..held).map(|tick| weave(tick, self.steady));
        let message = Message::Inputs {
            player: REMOTE as u8,
            first: self.sent,
            run: run.collect(),
        };
        self.sent = held;
        vec![(SocketAddr::from(NOWHERE), message)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::FRAME_MICROS;
    use crate::human::Driving;
    use crate::net_race::Certainty;
    use crate::net_stats::Rollbacks;
    use crate::session::Session;

    const TICKS: u32 = 400;

    /// The session's frame of `micros`.
    fn local<'a>(session: &'a mut Session, driving: &'a [Driving], micros: u64) -> LocalFrame<'a> {
        LocalFrame {
            session,
            driving,
            micros,
        }
    }

    /// A race of the tests' two humans, the other's inputs here as `scene` has them, each side
    /// held for `steady` ticks; its last ones then all in: every tick certain.
    fn race(scene: NetScene, steady: u32) -> Option<(Session, Rollbacks)> {
        let (mut session, _) = crate::session::tests::two_humans()?;
        session.show(&[0]);
        let route = Route::Host {
            drivers: vec![None, Some(SocketAddr::from(NOWHERE))],
        };
        let mut race = NetRace::new(2, vec![0], route);
        let mut remote = Remote::new(scene).expect("a port");
        remote.steady = steady;
        let driving = [Driving {
            held: Input::ACCELERATE,
            ..Driving::default()
        }];
        while session.ticks < TICKS {
            let before = session.ticks;
            remote
                .frame(&mut race, local(&mut session, &driving, FRAME_MICROS))
                .expect("a frame");
            assert_eq!(session.ticks, before + 1, "{scene:?}: a tick a frame");
        }
        let rollbacks = race.rollbacks();

        let late = remote.inputs_to(TICKS + INPUT_DELAY_TICKS);
        race.frame(&remote.link, late, local(&mut session, &driving, 0))
            .expect("a frame");
        assert_eq!(race.certainty(), Certainty::Certain);
        Some((session, rollbacks))
    }

    /// In time nothing is resimulated; at worst the 12 predicted ticks are, every frame.
    /// Resimulated or not, the same inputs give the same race.
    #[test]
    fn late_inputs_cost_rollbacks_and_change_nothing() {
        for scene in [NetScene::Wifi, NetScene::Worst] {
            let steady = scene.steady();
            let (Some((in_time, none)), Some((late, cost))) =
                (race(NetScene::InTime, steady), race(scene, steady))
            else {
                eprintln!("no game data: skipped");
                return;
            };
            assert_eq!(none, Rollbacks::default());
            assert_eq!(in_time.checksum(), late.checksum(), "{scene:?}");

            if scene == NetScene::Worst {
                assert_eq!(cost.deepest, MAX_PREDICTION_TICKS);
                assert!(cost.frames > TICKS - 2 * MAX_PREDICTION_TICKS, "{cost:?}");
            } else {
                assert!(cost.frames > 0 && cost.deepest < BURST, "{cost:?}");
            }
        }
    }
}
