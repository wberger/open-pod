// SPDX-License-Identifier: GPL-3.0-or-later
//! Network races: machines in lockstep, exchanging inputs over UDP, or another transport's
//! datagrams.

mod discovery;
mod host;
mod link;
mod lockstep;
pub mod protocol;
mod roster;

pub use discovery::{Browser, DISCOVERY_PORT, STALE, Session, broadcast, host_port};
pub use host::{Client, GONE_AFTER, Host, Joining, Received};
pub use link::{Datagrams, Link, Peer};
pub use lockstep::{Lockstep, RUN, TickInput};
pub use protocol::{DecodeError, Message, pack, unpack};
pub use roster::{Doors, MOST_PLAYERS, Member, Refusal, Roster};
