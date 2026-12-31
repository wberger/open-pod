// SPDX-License-Identifier: GPL-3.0-or-later
//! The wire format: every datagram is a header and one message.
//!
//! ```text
//!  0      4        6
//!  "POD2" version  message (postcard)
//! ```
//!
//! A datagram of another program or another version is refused, so builds that would not
//! stay in lockstep never meet.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::lockstep::TickInput;
use crate::roster::Refusal;

/// The first bytes of every datagram.
pub const MAGIC: [u8; 4] = *b"POD2";
/// The protocol's version: raised whenever a message, the simulation or its digest
/// ([`Message::Check`]) changes.
pub const VERSION: u16 = 6;
const HEADER: usize = MAGIC.len() + size_of::<u16>();

/// What machines tell each other. Times are microseconds on the sender's clock
/// ([`crate::Link::now`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    /// Asks for a [`Message::Pong`].
    Ping {
        /// When, on the asking clock.
        sent: u64,
    },
    /// Answers a ping.
    Pong {
        /// The ping's time.
        sent: u64,
        /// When it was answered, on the answering clock.
        answered: u64,
    },
    /// A player's inputs from a tick on ([`crate::Lockstep::since`]).
    Inputs {
        /// Whose.
        player: u8,
        /// The first's tick.
        first: u32,
        /// One per tick.
        run: Vec<TickInput>,
    },
    /// The sender's acknowledgement ([`crate::Lockstep::held`]).
    Held {
        /// By player, how many ticks of inputs it holds.
        ticks: Vec<u32>,
    },
    /// A host's, to the LAN ([`crate::Browser`]).
    Announce {
        /// The session's name.
        name: String,
        /// Its humans.
        players: u8,
    },
    /// A machine asks the host for slots, again until answered.
    Join {
        /// Its humans' names: one, two in split screen.
        names: Vec<String>,
        /// The digest of its game data: the host's must be the same.
        data: u64,
    },
    /// The host's yes: the joiner's humans' slots.
    Welcome {
        /// By human.
        slots: Vec<u8>,
    },
    /// The host's no, or its throwing out.
    Refused(Refusal),
    /// The host's lobby, to each client, again and again: opaque here, the front end's
    /// ([`pack`]).
    Lobby(Vec<u8>),
    /// A client's own humans' rows, to the host, again and again: the front end's.
    Seats(Vec<u8>),
    /// A client leaves, or the host closes the session.
    Leave,
    /// A client's humans' cars, again until the race starts: the game's.
    Picks(Vec<u8>),
    /// The host's race, every racer's car and grid place, again until loaded: the game's.
    Start(Vec<u8>),
    /// A client has loaded the race, again until told to go.
    Loaded,
    /// The host: every machine has loaded, tick 0 runs.
    Go,
    /// The host's: these players left, each from this tick on, neutral; every frame.
    Retired {
        /// By player, the first tick without them.
        players: Vec<(u8, u32)>,
    },
    /// A client's digest of its race at a tick, once a second: the host compares its own.
    Check {
        /// The tick.
        tick: u32,
        /// The digest.
        sum: u64,
    },
}

/// Why a datagram is refused.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DecodeError {
    /// Shorter than the header.
    #[error("shorter than the header")]
    Short,
    /// Another program's.
    #[error("not ours")]
    Foreign,
    /// Another version's.
    #[error("protocol version {0}, ours {VERSION}")]
    Version(u16),
    /// A message that does not decode.
    #[error("bad message: {0}")]
    Body(#[from] postcard::Error),
}

/// A message as a datagram.
#[must_use]
pub fn encode(message: &Message) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER + 16);
    bytes.extend_from_slice(&MAGIC);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    postcard::to_io(message, &mut bytes).expect("a Vec takes every write");
    bytes
}

/// A value as [`Message::Lobby`]'s or [`Message::Seats`]'s bytes.
#[must_use]
pub fn pack<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a Vec takes every write")
}

/// [`pack`]'s value back.
pub fn unpack<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, DecodeError> {
    Ok(postcard::from_bytes(bytes)?)
}

/// A datagram's message.
pub fn decode(bytes: &[u8]) -> Result<Message, DecodeError> {
    let (magic, rest) = bytes
        .split_at_checked(MAGIC.len())
        .ok_or(DecodeError::Short)?;
    if magic != MAGIC {
        return Err(DecodeError::Foreign);
    }
    let (version, body) = rest.split_at_checked(2).ok_or(DecodeError::Short)?;
    let version = u16::from_le_bytes([version[0], version[1]]);
    if version != VERSION {
        return Err(DecodeError::Version(version));
    }
    Ok(postcard::from_bytes(body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_come_back_as_sent() {
        for message in [
            Message::Ping { sent: 7 },
            Message::Pong {
                sent: u64::MAX,
                answered: 0,
            },
            Message::Inputs {
                player: 3,
                first: 70,
                run: vec![
                    TickInput::NEUTRAL,
                    TickInput {
                        flags: 33,
                        steer: Some(-32_768),
                        throttle: Some(65_536),
                        brake: None,
                    },
                ],
            },
            Message::Held {
                ticks: vec![0, 12, u32::MAX],
            },
            Message::Announce {
                name: "Sunday".into(),
                players: 3,
            },
            Message::Join {
                names: vec!["Ann".into(), "Bob".into()],
                data: u64::MAX,
            },
            Message::Welcome { slots: vec![2, 3] },
            Message::Refused(Refusal::Full),
            Message::Lobby(pack(&("Ann", 3_u8))),
            Message::Seats(Vec::new()),
            Message::Leave,
            Message::Picks(vec![1]),
            Message::Start(vec![2, 3]),
            Message::Loaded,
            Message::Go,
            Message::Check { tick: 60, sum: 7 },
            Message::Retired {
                players: vec![(3, 900)],
            },
        ] {
            assert_eq!(decode(&encode(&message)), Ok(message));
        }
    }

    #[test]
    fn packed_values_come_back() {
        let value = (vec![Some("Ann".to_owned()), None], 30_u8);
        assert_eq!(unpack(&pack(&value)), Ok(value));
        assert!(unpack::<String>(&[255]).is_err());
    }

    #[test]
    fn strangers_are_refused() {
        let mut bytes = encode(&Message::Ping { sent: 1 });
        assert_eq!(decode(&bytes[..5]), Err(DecodeError::Short));

        bytes[4] = 9;
        assert!(matches!(decode(&bytes), Err(DecodeError::Version(_))));

        bytes[0] = b'X';
        assert_eq!(decode(&bytes), Err(DecodeError::Foreign));

        let mut cut = encode(&Message::Pong {
            sent: 1,
            answered: 2,
        });
        cut.truncate(HEADER + 1);
        assert!(matches!(decode(&cut), Err(DecodeError::Body(_))));
    }
}
