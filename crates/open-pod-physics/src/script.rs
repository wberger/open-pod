// SPDX-License-Identifier: GPL-3.0-or-later
//! The track's event scripts: chains of events run when a car crosses a beacon, a phase begins or
//! an animation reaches a frame. [`Script`] reads every chain of a track once; a run walks one,
//! evaluating its conditions and macros, and returns its effects in chain order, for the race, the
//! computer drivers, the camera, the sounds and the animations to carry out.
//!
//! ```text
//!   ? Tour 0b110          a condition; false skips to the matching ...Sinon... or FIN-COND
//!   DEBUT-COND
//!     P-Chrono Tour       runs when true
//!   ...Sinon...
//!     Macro 2             runs when false: macro 2's chain, inline
//!   FIN-COND
//!   }}} (Rupture)         ends the chain, or the macro's
//! ```
//!
//! *A fix:* the game gives `DEBUT-COND` and `FIN-COND` one handler, so its skip counts both as
//! openings and runs off the chain's end unless a false condition has a `...Sinon...` and a true
//! one has none. Here they pair up.

use open_pod_formats::track::{EventParameters, Track, TrackEvent};
use open_pod_math::{Fixed, FixedVec3, Rand};

use crate::beacons::{BeaconCrossing, CrossingDirection, TunnelEvent};
use crate::camera_script::CameraEvent;
use crate::car::Car;
use crate::graph::Graph;

/// Steps a run may take, macros included: a chain longer than this loops.
const LONGEST_RUN: usize = 4096;
/// `? Proba Unique p` holds when `rand() % 100 ≤ p`.
const PERCENT: u32 = 100;
/// Seed of the conditions' draws: `rand` as the C library starts it.
const RAND_SEED: u32 = 1;
/// The files cut the type names to this many characters.
const NAME_LENGTH: usize = 14;
/// An animation event's parameters: `{int32 enabled, index, sector; char name[32]}`.
const TARGET_NAME: usize = 12;
const TARGET_SIZE: usize = 0x2C;
/// `Deplace Anim`'s parameters: `{int32 dx, dy, calls}`.
const SHUTTLE_SIZE: usize = 12;
/// The phase run when the race starts.
pub const START_PHASE: &str = "Depart";

/// The event types with parameters, by the names the game registers them with.
mod name {
    pub(super) const MACRO: &str = "Macro";
    pub(super) const ENABLE_MACRO: &str = "Active Macro";
    pub(super) const DISABLE_MACRO: &str = "Desactive Macro";
    pub(super) const REPLACE_MACRO: &str = "Remplace Macro";
    pub(super) const SWAP_MACROS: &str = "Echange Macros";
    pub(super) const INIT_MACRO: &str = "Init Macro";
    pub(super) const LAP: &str = "? Tour";
    pub(super) const CHANCE: &str = "? Proba Unique";
    pub(super) const SHUTTLE_ANIMATION: &str = "Deplace Anim";
    pub(super) const LAUNCH_ANIMATION: &str = "Lance Anim";
    pub(super) const FIX_ANIMATION: &str = "Fige Anim";
    pub(super) const HALT_ANIMATION: &str = "Arret Anim";
    pub(super) const SOUND_AT_BEACON: &str = "Son Source";
    pub(super) const SOUND_STATIC: &str = "Son Statique";
    pub(super) const SOUND_AT_SPEAKER: &str = "Son Localisé";
    pub(super) const STOP_SPEAKER: &str = "Tue Sons Localisés";
    pub(super) const CAR_EFFECT: &str = "Reverb Voiture";
    pub(super) const ALL_CARS_EFFECT: &str = "Reset Reverb Voit";
    pub(super) const CEILING: &str = "Camera Plafond";
}

/// The event types without parameters, by the names the game registers them with. The others
/// either do nothing or are read with their parameters ([`name`]).
const PLAIN: [(&str, Event); 27] = [
    ("DEBUT-COND", Event::Open),
    ("...Sinon...", Event::Else),
    ("FIN-COND", Event::Close),
    ("}}} (Rupture)", Event::Break),
    (
        "All Macros ON",
        Event::Macro(MacroEvent::All(MacroSwitch::On)),
    ),
    (
        "All Macros OFF",
        Event::Macro(MacroEvent::All(MacroSwitch::Off)),
    ),
    ("? Joueur", Event::If(Condition::Human)),
    ("? Concurrent", Event::If(Condition::Computer)),
    (
        "P-Chrono Inter",
        Event::Effect(Action::Timing(Timing::Checkpoint)),
    ),
    (
        "P-Chrono Tour",
        Event::Effect(Action::Timing(Timing::LapLine)),
    ),
    ("Troncon", Event::Driver(DriverEvent::Section)),
    ("Contrainte", Event::Driver(DriverEvent::Constraint)),
    ("Decision PIT", Event::Driver(DriverEvent::PitDecision)),
    ("Pistes cachees", Event::Effect(Action::RevealShortcuts)),
    (
        "Fin Dep L",
        Event::Effect(Action::HandOver(Controller::Human)),
    ),
    (
        "Fin Course",
        Event::Effect(Action::HandOver(Controller::Computer)),
    ),
    (
        "Relance Anim",
        Event::Effect(Action::Animation(AnimationEvent::Restart)),
    ),
    (
        "Reinit Anim",
        Event::Effect(Action::Animation(AnimationEvent::Reinit)),
    ),
    (
        "Stop Anim",
        Event::Effect(Action::Animation(AnimationEvent::Stop)),
    ),
    (
        "Bloque Anim",
        Event::Effect(Action::Animation(AnimationEvent::Freeze)),
    ),
    (
        "Tue Sons Source",
        Event::Effect(Action::Sound(TrackSound::StopBeacon)),
    ),
    (
        "Tue Sons Statiques",
        Event::Effect(Action::Sound(TrackSound::StopStatic)),
    ),
    (
        "Wrong-Way OFF",
        Event::Effect(Action::WrongWay(WrongWayCheck::Off)),
    ),
    (
        "Wrong-Way ON",
        Event::Effect(Action::WrongWay(WrongWayCheck::On)),
    ),
    (
        "Tunnel Entree",
        Event::Effect(Action::Tunnel(TunnelEvent::Enter)),
    ),
    (
        "Tunnel Sortie",
        Event::Effect(Action::Tunnel(TunnelEvent::Leave)),
    ),
    (
        "Camera Libre",
        Event::Effect(Action::Camera(CameraEvent::Free)),
    ),
];

/// The event lists of a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventList {
    /// The beacons' chains (`.bal`).
    Beacons,
    /// The phases' chains (`.pha`).
    Phases,
    /// The chains animations run at frames (`.anc`).
    Animations,
    /// The macros' chains (`.mev`).
    Macros,
}

const LISTS: usize = 4;

/// One event of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventRef {
    /// Its list.
    pub list: EventList,
    /// Its index in the list.
    pub index: usize,
}

/// A timing event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    /// `P-Chrono Inter`: a sector ends, if the beacon is the expected one.
    Checkpoint,
    /// `P-Chrono Tour`: the lap line.
    LapLine,
}

/// An event the computer drivers answer. The game rewrites their parameters at load: the drivers'
/// tables key them by event ([`crate::AiTrack`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverEvent {
    /// `Troncon`: a section begins.
    Section,
    /// `Contrainte`: a constraint on the driving.
    Constraint,
    /// `Decision PIT`: into the pits, or not.
    PitDecision,
}

/// Whether the wrong-way detection runs for a car.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WrongWayCheck {
    /// Counting checks driven the wrong way.
    #[default]
    On,
    /// Not counting: `Wrong-Way OFF` until a `Wrong-Way ON`.
    Off,
}

/// Who drives a human's car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    /// The player: `Fin Dep L`, the end of a rolling start.
    Human,
    /// A computer driver: `Fin Course`, home after the finish.
    Computer,
}

/// A sound event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackSound {
    /// `Son Source`: an event of the track bank, at the beacon's first corner.
    AtBeacon(u16),
    /// `Son Statique`: an event of the track bank, without a position.
    Static(u16),
    /// `Son Localisé`: a speaker, by its index from 0, plays its sound.
    Speaker(usize),
    /// `Tue Sons Source`: the beacons' sounds stop.
    StopBeacon,
    /// `Tue Sons Statiques`: the sounds without a position stop.
    StopStatic,
    /// `Tue Sons Localisés`: a speaker's sounds stop.
    StopSpeaker(usize),
    /// `Reverb Voiture`: an effect event on the car, heard while it is viewed.
    CarEffect(u16),
    /// `Reset Reverb Voit`: the same on every car.
    AllCarsEffect(u16),
}

/// An animation placement named by an event: list 0 is the global one, `1 + s` sector `s`'s, as
/// [`open_pod_formats::track::Animations::placements`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationTarget {
    /// The list.
    pub list: usize,
    /// The placement in the list.
    pub index: usize,
}

/// What an event does to an animation. Without a target, it is the animation that ran the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationEvent {
    /// `Relance Anim`: back to frame 0, playing.
    Restart,
    /// `Reinit Anim`: back to frame 0, stopped.
    Reinit,
    /// `Stop Anim`: stopped where it is.
    Stop,
    /// `Bloque Anim`: frozen.
    Freeze,
    /// `Deplace Anim`: moved.
    Shift(FixedVec3),
    /// `Lance Anim`: playing, and no longer frozen.
    Launch(AnimationTarget),
    /// `Fige Anim`: frozen.
    Fix(AnimationTarget),
    /// `Arret Anim`: stopped.
    Halt(AnimationTarget),
}

/// An effect of an event, for who carries it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Lap and sector timing.
    Timing(Timing),
    /// A computer driver's event.
    Driver(DriverEvent, EventRef),
    /// `Pistes cachees`: the hidden shortcuts open.
    RevealShortcuts,
    /// The chase camera's ceiling.
    Camera(CameraEvent),
    /// The tunnel echo.
    Tunnel(TunnelEvent),
    /// The wrong-way detection.
    WrongWay(WrongWayCheck),
    /// A human's car changes driver.
    HandOver(Controller),
    /// A sound.
    Sound(TrackSound),
    /// An animation.
    Animation(AnimationEvent),
}

/// A beacon crossing's effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect {
    /// The crossing.
    pub crossing: BeaconCrossing,
    /// What it does.
    pub action: Action,
}

/// Whether a racer is a human or a computer driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RacerKind {
    /// A player.
    Human,
    /// A computer driver.
    Computer,
}

/// The racer a chain runs for, as its conditions read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Racer {
    /// Human or computer.
    pub kind: RacerKind,
    /// Its lap: 0 before the first crossing of the line.
    pub lap: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Condition {
    /// The lap's bit is set in the mask.
    Lap(u32),
    Human,
    Computer,
    /// A draw of `rand() % 100` is at most this.
    Chance(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MacroSwitch {
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MacroEvent {
    Run(usize),
    /// Its own chain back, unless it has one.
    Enable(usize),
    Disable(usize),
    /// Its own chain back.
    Reset(usize),
    All(MacroSwitch),
    /// `to` takes `from`'s chain.
    Replace {
        from: usize,
        to: usize,
    },
    Swap(usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Open,
    Else,
    Close,
    Break,
    If(Condition),
    Macro(MacroEvent),
    Driver(DriverEvent),
    /// `Deplace Anim`: back by `step` for half the calls, forth for the other half.
    Shuttle {
        step: FixedVec3,
        calls: i32,
    },
    Effect(Action),
    /// No effect: `Aff Env ON/OFF`, `Degats On/Off`, `N-Chrono Inter/Tour`, or what cannot be
    /// read.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Node {
    event: Event,
    next: Option<usize>,
}

/// A track's chains, read once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script {
    lists: [Vec<Node>; LISTS],
    /// Per beacon of the forward direction, its forward and backward chain.
    beacons: Vec<[Option<usize>; 2]>,
    phases: Vec<(String, Option<usize>)>,
    /// Per macro, its own chain.
    macros: Vec<Option<usize>>,
}

/// What the scripts change as they run: the macros' chains, the conditions' draws, the
/// animations' shuttle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptState {
    macros: Vec<Option<usize>>,
    rand: Rand,
    /// `Deplace Anim`'s count of calls: one for all.
    shuttle: i32,
}

impl ScriptState {
    /// Every macro with its own chain, as the race starts.
    #[must_use]
    pub fn new(script: &Script) -> Self {
        Self {
            macros: script.macros.clone(),
            rand: Rand::seeded(RAND_SEED),
            shuttle: 0,
        }
    }

    /// `Deplace Anim`'s move of this call.
    fn shuttle(&mut self, step: FixedVec3, calls: i32) -> FixedVec3 {
        let count = self.shuttle;
        let half = calls / 2;
        let mut moved = FixedVec3::ZERO;
        let mut next = count;
        if (0..half).contains(&count) {
            moved -= step;
            next = count + 1;
        }
        if (half..calls).contains(&count) {
            moved += step;
            next = count + 1;
        }
        if count >= calls {
            next = 0;
        }
        self.shuttle = next;
        moved
    }
}

impl Script {
    /// The chains of the track's forward direction.
    #[must_use]
    pub fn new(track: &Track) -> Self {
        let decode = |events: &[TrackEvent]| -> Vec<Node> {
            events
                .iter()
                .map(|event| Node {
                    event: decode(track, event),
                    next: event.next,
                })
                .collect()
        };
        let direction = &track.forward;
        let (beacons, beacon_events) = direction.beacons.as_ref().map_or_else(
            || (Vec::new(), Vec::new()),
            |file| {
                let heads = (file.beacons.iter())
                    .map(|b| [b.event_forward, b.event_backward])
                    .collect();
                (heads, decode(&file.events))
            },
        );
        let animation_events = track
            .animations
            .as_ref()
            .map_or_else(Vec::new, |a| decode(&a.events));
        let macro_events = decode(&track.macros.events);
        let macros = (track.macros.chains.iter())
            .map(|&first| {
                usize::try_from(first)
                    .ok()
                    .filter(|&i| i < macro_events.len())
            })
            .collect();
        Self {
            lists: [
                beacon_events,
                decode(&direction.phases.events),
                animation_events,
                macro_events,
            ],
            beacons,
            phases: direction.phases.named.clone(),
            macros,
        }
    }

    /// The chain a beacon crossing runs.
    #[must_use]
    pub fn crossing(
        &self,
        crossing: BeaconCrossing,
        racer: Racer,
        state: &mut ScriptState,
    ) -> Vec<Action> {
        let first = self
            .beacons
            .get(crossing.beacon)
            .and_then(|heads| heads[crossing.direction as usize]);
        self.run(EventList::Beacons, first, Some(racer), state)
    }

    /// Whether crossing a beacon this way runs a chain.
    #[must_use]
    pub fn has_chain(&self, beacon: usize, direction: CrossingDirection) -> bool {
        self.beacons
            .get(beacon)
            .is_some_and(|heads| heads[direction as usize].is_some())
    }

    /// A phase's chain, for the first racer.
    #[must_use]
    pub fn phase(&self, name: &str, racer: Racer, state: &mut ScriptState) -> Vec<Action> {
        let first = (self.phases.iter())
            .find(|(phase, _)| phase == name)
            .and_then(|&(_, first)| first);
        self.run(EventList::Phases, first, Some(racer), state)
    }

    /// The chain an animation runs at a frame: no racer.
    #[must_use]
    pub fn animation_event(&self, event: usize, state: &mut ScriptState) -> Vec<Action> {
        self.run(EventList::Animations, Some(event), None, state)
    }

    /// The first event of a chain that has one of these, walked without its conditions: how the
    /// game finds the events it rewrites at load.
    #[must_use]
    pub fn find_driver_event(&self, first: Option<usize>, wanted: DriverEvent) -> Option<EventRef> {
        let nodes = self.nodes(EventList::Beacons);
        let mut at = first;
        for _ in 0..nodes.len() {
            let index = at?;
            let node = nodes.get(index)?;
            if node.event == Event::Driver(wanted) {
                return Some(EventRef {
                    list: EventList::Beacons,
                    index,
                });
            }
            at = node.next;
        }
        None
    }

    /// A beacon's forward and backward chain.
    #[must_use]
    pub fn beacon_chains(&self, beacon: usize) -> [Option<usize>; 2] {
        self.beacons.get(beacon).copied().unwrap_or_default()
    }

    /// Beacons of the forward direction.
    #[must_use]
    pub fn beacon_count(&self) -> usize {
        self.beacons.len()
    }

    fn nodes(&self, list: EventList) -> &[Node] {
        &self.lists[list as usize]
    }

    fn run(
        &self,
        list: EventList,
        first: Option<usize>,
        racer: Option<Racer>,
        state: &mut ScriptState,
    ) -> Vec<Action> {
        let mut run = Run {
            script: self,
            racer,
            state,
            actions: Vec::new(),
            steps: LONGEST_RUN,
        };
        run.walk(list, first);
        run.actions
    }
}

/// A race's chains and what running them changed, lent to run a car's crossings.
pub struct Scripting<'a> {
    /// The chains.
    pub script: &'a Script,
    /// Their state.
    pub state: &'a mut ScriptState,
}

impl Scripting<'_> {
    /// Runs the chains of the car's crossings not run yet, as `racer`, and notes their effects on
    /// the car. The tunnel and the wrong-way check, which concern the car alone, take effect here.
    pub fn run_crossings(&mut self, car: &mut Car, racer: Racer, graph: Option<&Graph>) {
        let new = car.crossings[car.scripted.min(car.crossings.len())..].to_vec();
        car.scripted = car.crossings.len();
        for crossing in new {
            for action in self.script.crossing(crossing, racer, self.state) {
                match action {
                    Action::Tunnel(TunnelEvent::Enter) => car.in_tunnel = true,
                    Action::Tunnel(TunnelEvent::Leave) => car.in_tunnel = false,
                    Action::WrongWay(check) => car.check_wrong_way(check, graph),
                    _ => {}
                }
                car.effects.push(Effect { crossing, action });
            }
        }
    }
}

impl Car {
    /// Forgets the crossings and their effects: a new tick's begin.
    pub fn clear_crossings(&mut self) {
        self.crossings.clear();
        self.effects.clear();
        self.scripted = 0;
    }

    /// `Wrong-Way ON/OFF`: the count starts over; switched on, the car is found on the graph
    /// again.
    fn check_wrong_way(&mut self, check: WrongWayCheck, graph: Option<&Graph>) {
        self.wrong_way_check = check;
        self.wrong_way = 0;
        if check == WrongWayCheck::On
            && let (Some(graph), Some(from)) = (graph, self.graph_position)
        {
            self.graph_position = Some(graph.relocate(self.pos, from));
            self.graph_checked_at = self.pos;
        }
    }
}

/// One run of a chain.
struct Run<'a> {
    script: &'a Script,
    racer: Option<Racer>,
    state: &'a mut ScriptState,
    actions: Vec<Action>,
    steps: usize,
}

impl Run<'_> {
    fn walk(&mut self, list: EventList, first: Option<usize>) {
        let nodes = self.script.nodes(list);
        let mut at = first;
        while let Some(index) = at {
            let Some(node) = nodes.get(index) else {
                return;
            };
            let Some(steps) = self.steps.checked_sub(1) else {
                return;
            };
            self.steps = steps;
            at = match node.event {
                Event::Open | Event::Close | Event::Nothing => node.next,
                Event::Else => past_close(nodes, node.next),
                Event::Break => None,
                Event::If(condition) => {
                    if self.holds(condition) {
                        node.next
                    } else {
                        false_branch(nodes, node.next)
                    }
                }
                Event::Macro(event) => {
                    self.macro_event(event);
                    node.next
                }
                Event::Driver(event) => {
                    self.actions
                        .push(Action::Driver(event, EventRef { list, index }));
                    node.next
                }
                Event::Shuttle { step, calls } => {
                    let moved = self.state.shuttle(step, calls);
                    self.actions
                        .push(Action::Animation(AnimationEvent::Shift(moved)));
                    node.next
                }
                Event::Effect(action) => {
                    self.actions.push(action);
                    node.next
                }
            };
        }
    }

    /// Without a racer, a condition does not hold.
    fn holds(&mut self, condition: Condition) -> bool {
        let Some(racer) = self.racer else {
            return false;
        };
        match condition {
            Condition::Lap(mask) => 1u32
                .checked_shl(u32::from(racer.lap))
                .is_some_and(|bit| mask & bit != 0),
            Condition::Human => racer.kind == RacerKind::Human,
            Condition::Computer => racer.kind == RacerKind::Computer,
            Condition::Chance(percent) => (self.state.rand.draw() % PERCENT) as i32 <= percent,
        }
    }

    fn macro_event(&mut self, event: MacroEvent) {
        let own = |m: usize| self.script.macros.get(m).copied().flatten();
        let macros = &mut self.state.macros;
        match event {
            MacroEvent::Run(m) => {
                let chain = macros.get(m).copied().flatten();
                self.walk(EventList::Macros, chain);
            }
            MacroEvent::Enable(m) => {
                if let Some(chain) = macros.get_mut(m).filter(|chain| chain.is_none()) {
                    *chain = own(m);
                }
            }
            MacroEvent::Disable(m) => {
                if let Some(chain) = macros.get_mut(m) {
                    *chain = None;
                }
            }
            MacroEvent::Reset(m) => {
                if let Some(chain) = macros.get_mut(m) {
                    *chain = own(m);
                }
            }
            MacroEvent::All(switch) => {
                for (m, chain) in macros.iter_mut().enumerate() {
                    *chain = match switch {
                        MacroSwitch::On => own(m),
                        MacroSwitch::Off => None,
                    };
                }
            }
            MacroEvent::Replace { from, to } => {
                if let (Some(&chain), true) = (macros.get(from), to < macros.len()) {
                    macros[to] = chain;
                }
            }
            MacroEvent::Swap(a, b) => {
                if a < macros.len() && b < macros.len() {
                    macros.swap(a, b);
                }
            }
        }
    }
}

/// Where a false condition goes on: past the next `DEBUT-COND`, to after its `...Sinon...` or
/// its `FIN-COND`.
fn false_branch(nodes: &[Node], from: Option<usize>) -> Option<usize> {
    let mut at = from;
    for _ in 0..nodes.len() {
        let node = nodes.get(at?)?;
        if node.event == Event::Open {
            return branch_end(nodes, node.next, BranchEnd::ElseOrClose);
        }
        at = node.next;
    }
    None
}

/// Where a `...Sinon...` reached in its true branch goes on: after its `FIN-COND`.
fn past_close(nodes: &[Node], from: Option<usize>) -> Option<usize> {
    branch_end(nodes, from, BranchEnd::Close)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BranchEnd {
    ElseOrClose,
    Close,
}

/// After the event that ends the branch begun just before `from`, nested conditions skipped.
fn branch_end(nodes: &[Node], from: Option<usize>, end: BranchEnd) -> Option<usize> {
    let mut depth = 1usize;
    let mut at = from;
    for _ in 0..nodes.len() {
        let node = nodes.get(at?)?;
        match node.event {
            Event::Open => depth += 1,
            Event::Close => {
                depth -= 1;
                if depth == 0 {
                    return node.next;
                }
            }
            Event::Else if depth == 1 && end == BranchEnd::ElseOrClose => return node.next,
            _ => {}
        }
        at = node.next;
    }
    None
}

/// Whether a type name, as the file stores it, is `name`.
fn is(stored: &str, name: &str) -> bool {
    stored
        .chars()
        .take(NAME_LENGTH)
        .eq(name.chars().take(NAME_LENGTH))
}

fn decode(track: &Track, event: &TrackEvent) -> Event {
    let Some(stored) = track.event_types.get(event.kind) else {
        return Event::Nothing;
    };
    if let Some(&(_, plain)) = PLAIN.iter().find(|(name, _)| is(stored, name)) {
        return plain;
    }
    let empty = EventParameters::default();
    let parameters = track.event_parameters.get(event.kind).unwrap_or(&empty);
    let decoded = macro_event(track, stored, event.param)
        .or_else(|| with_parameters(track, stored, parameters, event.param));
    decoded.unwrap_or(Event::Nothing)
}

/// A macro event: its parameter picks from the macro tables (`Macros`).
fn macro_event(track: &Track, stored: &str, param: i32) -> Option<Event> {
    let macros = &track.macros;
    let valid = |m: i32| usize::try_from(m).ok().filter(|&m| m < macros.chains.len());
    let index = usize::try_from(param).ok();
    let listed = |list: &[i32]| valid(*list.get(index?)?);
    let pair = |list: &[(i32, i32)]| {
        let (a, b) = *list.get(index?)?;
        Some((valid(a)?, valid(b)?))
    };
    let event = if is(stored, name::MACRO) {
        MacroEvent::Run(valid(param)?)
    } else if is(stored, name::ENABLE_MACRO) {
        MacroEvent::Enable(listed(&macros.enabled)?)
    } else if is(stored, name::DISABLE_MACRO) {
        MacroEvent::Disable(listed(&macros.disabled)?)
    } else if is(stored, name::INIT_MACRO) {
        MacroEvent::Reset(listed(&macros.init)?)
    } else if is(stored, name::REPLACE_MACRO) {
        let (from, to) = pair(&macros.replace)?;
        MacroEvent::Replace { from, to }
    } else if is(stored, name::SWAP_MACROS) {
        let (a, b) = pair(&macros.swap)?;
        MacroEvent::Swap(a, b)
    } else {
        return None;
    };
    Some(Event::Macro(event))
}

/// An event that reads its parameter record.
fn with_parameters(
    track: &Track,
    stored: &str,
    parameters: &EventParameters,
    param: i32,
) -> Option<Event> {
    let int = || parameters.int(param);
    let word = || int().map(|value| value as u16);
    // Speakers count from 1.
    let speaker = || usize::try_from(int()?).ok()?.checked_sub(1);
    let animation = |event: fn(AnimationTarget) -> AnimationEvent| {
        let target = target(track, parameters, param);
        Some(target.map_or(Event::Nothing, |t| {
            Event::Effect(Action::Animation(event(t)))
        }))
    };
    let sound = |sound: TrackSound| Event::Effect(Action::Sound(sound));
    let named = |name: &str| is(stored, name);
    if named(name::LAP) {
        Some(Event::If(Condition::Lap(int()? as u32)))
    } else if named(name::CHANCE) {
        Some(Event::If(Condition::Chance(int()?)))
    } else if named(name::SHUTTLE_ANIMATION) {
        shuttle(parameters, param)
    } else if named(name::LAUNCH_ANIMATION) {
        animation(AnimationEvent::Launch)
    } else if named(name::FIX_ANIMATION) {
        animation(AnimationEvent::Fix)
    } else if named(name::HALT_ANIMATION) {
        animation(AnimationEvent::Halt)
    } else if named(name::SOUND_AT_BEACON) {
        Some(sound(TrackSound::AtBeacon(word()?)))
    } else if named(name::SOUND_STATIC) {
        Some(sound(TrackSound::Static(word()?)))
    } else if named(name::SOUND_AT_SPEAKER) {
        Some(sound(TrackSound::Speaker(speaker()?)))
    } else if named(name::STOP_SPEAKER) {
        Some(sound(TrackSound::StopSpeaker(speaker()?)))
    } else if named(name::CAR_EFFECT) {
        Some(sound(TrackSound::CarEffect(word()?)))
    } else if named(name::ALL_CARS_EFFECT) {
        Some(sound(TrackSound::AllCarsEffect(word()?)))
    } else if named(name::CEILING) {
        let ceiling = Fixed::from_int(int().unwrap_or_default());
        Some(Event::Effect(Action::Camera(CameraEvent::Ceiling(ceiling))))
    } else {
        None
    }
}

/// `Deplace Anim`'s step, in whole units, and its count of calls.
fn shuttle(parameters: &EventParameters, param: i32) -> Option<Event> {
    let bytes = parameters.get(param).filter(|b| b.len() >= SHUTTLE_SIZE)?;
    let at = |k: usize| i32::from_le_bytes(bytes[k * 4..k * 4 + 4].try_into().unwrap_or_default());
    Some(Event::Shuttle {
        step: FixedVec3::new(Fixed::from_int(at(0)), Fixed::from_int(at(1)), Fixed::ZERO),
        calls: at(2),
    })
}

/// The placement an animation event names: enabled, with the track's animation file
/// name, in a list that has it. The index counts from 1 in the list's order.
fn target(track: &Track, parameters: &EventParameters, param: i32) -> Option<AnimationTarget> {
    let animations = track.animations.as_ref()?;
    let bytes = parameters.get(param).filter(|b| b.len() >= TARGET_SIZE)?;
    let at = |k: usize| i32::from_le_bytes(bytes[k * 4..k * 4 + 4].try_into().unwrap_or_default());
    let name = &bytes[TARGET_NAME..TARGET_SIZE];
    let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
    let (enabled, index, sector) = (at(0), at(1), at(2));
    if enabled == 0 || name != animations.name.as_bytes() {
        return None;
    }
    let list = if sector == -1 {
        0
    } else {
        usize::try_from(sector).ok()? + 1
    };
    let index = usize::try_from(index).ok()?.checked_sub(1)?;
    (index < animations.placements.get(list)?.len()).then_some(AnimationTarget { list, index })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUMAN: Racer = Racer {
        kind: RacerKind::Human,
        lap: 1,
    };
    const COMPUTER: Racer = Racer {
        kind: RacerKind::Computer,
        lap: 1,
    };
    const LINE: Action = Action::Timing(Timing::LapLine);
    const CHECK: Action = Action::Timing(Timing::Checkpoint);

    /// One chain from beacon 0's forward head, its events in order.
    fn script(events: &[Event]) -> Script {
        chained(events, Vec::new(), Vec::new())
    }

    fn chained(events: &[Event], macro_events: Vec<Node>, macros: Vec<Option<usize>>) -> Script {
        let nodes = events
            .iter()
            .enumerate()
            .map(|(k, &event)| Node {
                event,
                next: (k + 1 < events.len()).then_some(k + 1),
            })
            .collect();
        Script {
            lists: [nodes, Vec::new(), Vec::new(), macro_events],
            beacons: vec![[Some(0), None]],
            phases: Vec::new(),
            macros,
        }
    }

    fn cross(script: &Script, racer: Racer, state: &mut ScriptState) -> Vec<Action> {
        let crossing = BeaconCrossing {
            beacon: 0,
            direction: CrossingDirection::Forward,
        };
        script.crossing(crossing, racer, state)
    }

    fn run(events: &[Event], racer: Racer) -> Vec<Action> {
        let script = script(events);
        let mut state = ScriptState::new(&script);
        cross(&script, racer, &mut state)
    }

    #[test]
    fn a_plain_chain_runs_in_order() {
        let events = [Event::Effect(CHECK), Event::Nothing, Event::Effect(LINE)];
        assert_eq!(run(&events, HUMAN), [CHECK, LINE]);
    }

    #[test]
    fn a_condition_picks_its_branch() {
        let events = [
            Event::If(Condition::Human),
            Event::Open,
            Event::Effect(CHECK),
            Event::Else,
            Event::Effect(LINE),
            Event::Close,
            Event::Effect(Action::RevealShortcuts),
        ];
        assert_eq!(run(&events, HUMAN), [CHECK, Action::RevealShortcuts]);
        assert_eq!(run(&events, COMPUTER), [LINE, Action::RevealShortcuts]);
    }

    /// The shapes the game runs off the chain with: a true branch with an else, a false one without.
    #[test]
    fn conditions_nest_without_an_else() {
        let events = [
            Event::If(Condition::Computer),
            Event::Open,
            Event::If(Condition::Human),
            Event::Open,
            Event::Effect(CHECK),
            Event::Close,
            Event::Effect(LINE),
            Event::Close,
            Event::Effect(Action::RevealShortcuts),
        ];
        assert_eq!(run(&events, HUMAN), [Action::RevealShortcuts]);
        assert_eq!(run(&events, COMPUTER), [LINE, Action::RevealShortcuts]);
    }

    #[test]
    fn the_lap_mask_reads_the_racers_lap() {
        let events = [
            Event::If(Condition::Lap(0b100)),
            Event::Open,
            Event::Effect(LINE),
            Event::Close,
        ];
        let on_lap = |lap| run(&events, Racer { lap, ..HUMAN });
        assert_eq!(on_lap(2), [LINE]);
        assert_eq!(on_lap(1), []);
    }

    /// The first draw after `srand(1)`, modulo 100, holds from that percent up.
    #[test]
    fn chance_draws_from_rand() {
        let drawn = (Rand::seeded(RAND_SEED).draw() % PERCENT) as i32;
        let chance = |percent| {
            run(
                &[
                    Event::If(Condition::Chance(percent)),
                    Event::Open,
                    Event::Effect(LINE),
                    Event::Close,
                ],
                HUMAN,
            )
        };
        assert_eq!(chance(drawn), [LINE]);
        assert_eq!(chance(drawn - 1), []);
    }

    #[test]
    fn a_break_ends_the_chain() {
        let events = [Event::Effect(CHECK), Event::Break, Event::Effect(LINE)];
        assert_eq!(run(&events, HUMAN), [CHECK]);
    }

    /// Macro 0's chain is `CHECK, break, LINE`: the break ends the macro, not the beacon's chain.
    #[test]
    fn macros_run_inline_and_switch() {
        let macro_events = vec![
            Node {
                event: Event::Effect(CHECK),
                next: Some(1),
            },
            Node {
                event: Event::Break,
                next: Some(2),
            },
            Node {
                event: Event::Effect(LINE),
                next: None,
            },
        ];
        let script = chained(
            &[
                Event::Macro(MacroEvent::Run(0)),
                Event::Effect(Action::RevealShortcuts),
                Event::Macro(MacroEvent::Disable(0)),
            ],
            macro_events,
            vec![Some(0)],
        );
        let mut state = ScriptState::new(&script);
        assert_eq!(
            cross(&script, HUMAN, &mut state),
            [CHECK, Action::RevealShortcuts]
        );
        assert_eq!(cross(&script, HUMAN, &mut state), [Action::RevealShortcuts]);
    }

    #[test]
    fn macros_swap_and_replace_chains() {
        let one = |event| Node { event, next: None };
        let macro_events = vec![one(Event::Effect(CHECK)), one(Event::Effect(LINE))];
        let script = chained(
            &[
                Event::Macro(MacroEvent::Swap(0, 1)),
                Event::Macro(MacroEvent::Run(0)),
                Event::Macro(MacroEvent::Replace { from: 0, to: 1 }),
                Event::Macro(MacroEvent::Run(1)),
                Event::Macro(MacroEvent::Reset(0)),
                Event::Macro(MacroEvent::Run(0)),
            ],
            macro_events,
            vec![Some(0), Some(1)],
        );
        let mut state = ScriptState::new(&script);
        assert_eq!(cross(&script, HUMAN, &mut state), [LINE, LINE, CHECK]);
    }

    /// A macro that runs itself stops at the step limit.
    #[test]
    fn a_looping_macro_ends() {
        let macro_events = vec![Node {
            event: Event::Macro(MacroEvent::Run(0)),
            next: None,
        }];
        let script = chained(
            &[Event::Macro(MacroEvent::Run(0)), Event::Effect(LINE)],
            macro_events,
            vec![Some(0)],
        );
        let mut state = ScriptState::new(&script);
        let _ = cross(&script, HUMAN, &mut state);
    }

    /// Four calls: back, back, forth, forth; the fifth only starts the count again.
    #[test]
    fn the_shuttle_goes_back_and_forth() {
        let step = FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO);
        let mut state = ScriptState::new(&Script::default());
        let moves: Vec<_> = (0..6).map(|_| state.shuttle(step, 4)).collect();
        let back = FixedVec3::ZERO - step;
        assert_eq!(moves, [back, back, step, step, FixedVec3::ZERO, back]);
    }

    #[test]
    fn stored_names_are_cut_to_fourteen_characters() {
        assert!(is("Tue Sons Local", name::STOP_SPEAKER));
        assert!(is("Reset Reverb V", name::ALL_CARS_EFFECT));
        assert!(!is("Tue Sons Sourc", name::STOP_SPEAKER));
        assert!(!is("Tue Sons Stati", "Tue Sons Source"));
    }
}
