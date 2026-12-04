// SPDX-License-Identifier: GPL-3.0-or-later
//! Network races over the internet: `open-pod-net`'s datagrams through iroh, which punches holes through
//! NATs and relays what it cannot.
//!
//! ```text
//!  game thread                        iroh thread (tokio)
//!  Link ── send_to(addr, bytes) ──▶  commands ──▶ connection of addr ── QUIC datagram ──▶
//!       ◀─ recv_from ─────────────── received ◀── each connection's datagrams ◀──────────
//! ```
//!
//! Each remote machine stands at an address of its own (`fd00::n`), so `open-pod-net` keeps addressing
//! peers as on the LAN. A host's ticket names its endpoint; a client dials it.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv6Addr, SocketAddr};
use std::str::FromStr;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointAddr};
use iroh_tickets::endpoint::EndpointTicket;
use open_pod_net::Datagrams;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Our protocol, as iroh's connections name it.
const ALPN: &[u8] = b"pod2/race/1";
/// How long a host waits for a relay before giving its ticket without one.
const ONLINE_WAIT: Duration = Duration::from_secs(10);

/// Whether iroh's relays help: n0's, or none (both machines must then reach each other).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relays {
    /// n0's public relays: through any NAT.
    N0,
    /// Direct addresses only.
    Off,
}

/// What the endpoint does once bound.
enum Part {
    Host,
    Join(EndpointAddr),
}

/// The connections, by the address each remote machine stands at.
#[derive(Debug, Default)]
struct Peers {
    by_addr: HashMap<SocketAddr, Connection>,
    next: u16,
}

impl Peers {
    /// A new remote machine's address.
    fn stand_in(&mut self) -> SocketAddr {
        self.next += 1;
        SocketAddr::from((Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, self.next), 1))
    }
}

type Shared<T> = Arc<Mutex<T>>;

fn lock<T>(shared: &Shared<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A host's ticket, readable while its link runs.
#[derive(Clone, Debug)]
pub struct Ticket(Shared<Option<String>>);

impl Ticket {
    /// The ticket, once the host is online.
    #[must_use]
    pub fn get(&self) -> Option<String> {
        lock(&self.0).clone()
    }
}

/// The internet's datagrams: an iroh endpoint on its own thread.
#[derive(Debug)]
pub struct Internet {
    commands: UnboundedSender<(SocketAddr, Vec<u8>)>,
    received: Receiver<(SocketAddr, Vec<u8>)>,
    ticket: Shared<Option<String>>,
}

impl Internet {
    /// A host: its endpoint, whose ticket comes once it is online ([`Self::ticket`]).
    #[must_use]
    pub fn host(relays: Relays) -> Self {
        Self::start(relays, Part::Host).0
    }

    /// A client of the host the ticket names, and the address the host stands at. Until the
    /// connection is up, what is sent there is lost, as on the LAN.
    pub fn join(ticket: &str, relays: Relays) -> io::Result<(Self, SocketAddr)> {
        let ticket = EndpointTicket::from_str(ticket.trim())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let (internet, host) = Self::start(relays, Part::Join(ticket.endpoint_addr().clone()));
        Ok((internet, host.expect("a client's host")))
    }

    /// Whether `text` is a ticket.
    #[must_use]
    pub fn is_ticket(text: &str) -> bool {
        EndpointTicket::from_str(text.trim()).is_ok()
    }

    /// The host's ticket for the clients, once online.
    #[must_use]
    pub fn ticket(&self) -> Option<String> {
        lock(&self.ticket).clone()
    }

    /// The ticket to read later, once the link owns this.
    #[must_use]
    pub fn ticket_handle(&self) -> Ticket {
        Ticket(self.ticket.clone())
    }

    fn start(relays: Relays, part: Part) -> (Self, Option<SocketAddr>) {
        let (commands, orders) = unbounded_channel();
        let (deliver, received) = channel();
        let ticket = Shared::default();
        let peers = Shared::<Peers>::default();
        let host = match part {
            Part::Host => None,
            Part::Join(_) => Some(lock(&peers).stand_in()),
        };
        let run = Run {
            relays,
            part,
            host,
            peers,
            deliver,
            ticket: ticket.clone(),
        };
        let spawned = thread::Builder::new()
            .name("iroh".into())
            .spawn(move || run.thread(orders));
        if let Err(error) = spawned {
            log::warn!("no internet thread: {error}");
        }
        let internet = Self {
            commands,
            received,
            ticket,
        };
        (internet, host)
    }
}

impl Datagrams for Internet {
    fn send_to(&self, bytes: &[u8], to: SocketAddr) -> io::Result<()> {
        // A closed thread loses it, as a dead link would.
        let _ = self.commands.send((to, bytes.to_vec()));
        Ok(())
    }

    fn recv_from(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        match self.received.try_recv() {
            Ok((from, bytes)) => {
                let length = bytes.len().min(buffer.len());
                buffer[..length].copy_from_slice(&bytes[..length]);
                Ok(Some((length, from)))
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => Ok(None),
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)))
    }
}

/// The iroh thread's state.
struct Run {
    relays: Relays,
    part: Part,
    host: Option<SocketAddr>,
    peers: Shared<Peers>,
    deliver: Sender<(SocketAddr, Vec<u8>)>,
    ticket: Shared<Option<String>>,
}

impl Run {
    fn thread(self, orders: UnboundedReceiver<(SocketAddr, Vec<u8>)>) {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                log::warn!("no internet runtime: {error}");
                return;
            }
        };
        runtime.block_on(self.serve(orders));
    }

    /// Binds the endpoint, hosts or dials, then sends what the game gives until it lets go.
    async fn serve(self, mut orders: UnboundedReceiver<(SocketAddr, Vec<u8>)>) {
        let bound = match self.relays {
            Relays::N0 => Endpoint::builder(presets::N0),
            Relays::Off => Endpoint::builder(presets::N0DisableRelay),
        }
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await;
        let endpoint = match bound {
            Ok(endpoint) => endpoint,
            Err(error) => {
                log::warn!("no internet endpoint: {error}");
                return;
            }
        };
        match self.part {
            Part::Host => {
                tokio::spawn(announce(endpoint.clone(), self.relays, self.ticket.clone()));
                tokio::spawn(accept(
                    endpoint.clone(),
                    self.peers.clone(),
                    self.deliver.clone(),
                ));
            }
            Part::Join(addr) => {
                let host = self.host.expect("a client's host");
                tokio::spawn(dial(
                    endpoint.clone(),
                    addr,
                    host,
                    self.peers.clone(),
                    self.deliver.clone(),
                ));
            }
        }
        while let Some((to, bytes)) = orders.recv().await {
            let connection = lock(&self.peers).by_addr.get(&to).cloned();
            if let Some(connection) = connection
                && let Err(error) = connection.send_datagram(bytes.into())
            {
                log::debug!("internet datagram to {to}: {error}");
            }
        }
        endpoint.close().await;
    }
}

/// The host's ticket, once a relay is reached, or without one after [`ONLINE_WAIT`].
async fn announce(endpoint: Endpoint, relays: Relays, ticket: Shared<Option<String>>) {
    if relays == Relays::N0
        && tokio::time::timeout(ONLINE_WAIT, endpoint.online())
            .await
            .is_err()
    {
        log::warn!("no relay reached: the ticket has direct addresses only");
    }
    let text = EndpointTicket::new(endpoint.addr()).to_string();
    log::info!("internet ticket: {text}");
    *lock(&ticket) = Some(text);
}

/// Each machine that connects gets an address, and its datagrams flow to the game.
async fn accept(endpoint: Endpoint, peers: Shared<Peers>, deliver: Sender<(SocketAddr, Vec<u8>)>) {
    while let Some(incoming) = endpoint.accept().await {
        let peers = peers.clone();
        let deliver = deliver.clone();
        tokio::spawn(async move {
            let connection = match incoming.await {
                Ok(connection) => connection,
                Err(error) => {
                    log::debug!("internet connection refused: {error}");
                    return;
                }
            };
            let addr = {
                let mut peers = lock(&peers);
                let addr = peers.stand_in();
                peers.by_addr.insert(addr, connection.clone());
                addr
            };
            relay(connection, addr, &peers, &deliver).await;
        });
    }
}

/// The client's connection to its host.
async fn dial(
    endpoint: Endpoint,
    addr: EndpointAddr,
    host: SocketAddr,
    peers: Shared<Peers>,
    deliver: Sender<(SocketAddr, Vec<u8>)>,
) {
    let connection = match endpoint.connect(addr, ALPN).await {
        Ok(connection) => connection,
        Err(error) => {
            log::warn!("the host not reached: {error}");
            return;
        }
    };
    lock(&peers).by_addr.insert(host, connection.clone());
    relay(connection, host, &peers, &deliver).await;
}

/// A connection's datagrams to the game, until it closes.
async fn relay(
    connection: Connection,
    addr: SocketAddr,
    peers: &Shared<Peers>,
    deliver: &Sender<(SocketAddr, Vec<u8>)>,
) {
    while let Ok(bytes) = connection.read_datagram().await {
        if deliver.send((addr, bytes.to_vec())).is_err() {
            break;
        }
    }
    lock(peers).by_addr.remove(&addr);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Polls until a datagram comes, at most 10 s.
    fn receive(internet: &mut Internet) -> (Vec<u8>, SocketAddr) {
        let start = Instant::now();
        let mut buffer = [0; 1500];
        while start.elapsed() < Duration::from_secs(10) {
            if let Some((length, from)) = internet.recv_from(&mut buffer).expect("recv") {
                return (buffer[..length].to_vec(), from);
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("nothing came");
    }

    /// A client dials the host's ticket; the host answers at the client's address.
    #[test]
    fn a_client_reaches_its_host() {
        let mut host = Internet::host(Relays::Off);
        let start = Instant::now();
        let ticket = loop {
            if let Some(ticket) = host.ticket() {
                break ticket;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no ticket");
            thread::sleep(Duration::from_millis(5));
        };
        assert!(Internet::is_ticket(&ticket));
        let (mut client, to_host) = Internet::join(&ticket, Relays::Off).expect("ticket");

        // Lost until connected: said again, as open-pod-net's client does.
        let (said, from) = loop {
            client.send_to(b"hello", to_host).expect("send");
            let mut buffer = [0; 1500];
            thread::sleep(Duration::from_millis(20));
            if let Some((length, from)) = host.recv_from(&mut buffer).expect("recv") {
                break (buffer[..length].to_vec(), from);
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the host heard nothing"
            );
        };
        assert_eq!(said, b"hello");

        host.send_to(b"welcome", from).expect("send");
        assert_eq!(receive(&mut client), (b"welcome".to_vec(), to_host));
    }
}
