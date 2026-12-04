// SPDX-License-Identifier: GPL-3.0-or-later
//! `open-pod-net`'s host and client meet over iroh as over the LAN.

use std::net::SocketAddr;
use std::thread::sleep;
use std::time::{Duration, Instant};

use open_pod_iroh::{Internet, Relays};
use open_pod_net::{Client, Host, Joining, Link};

/// The client asks until the host's welcome comes through iroh; it gets its slot.
/// The game data's digest, the same on both.
const DATA: u64 = 0x5EED;

#[test]
fn a_client_joins_over_the_internet() {
    let names = |n: &str| vec![n.to_owned()];
    let internet = Internet::host(Relays::Off);
    let ticket = internet.ticket_handle();
    let mut host = Host::new(
        Link::over(Box::new(internet)),
        "Sunday".into(),
        &names("Ann"),
        DATA,
    );
    let start = Instant::now();
    let unheard = SocketAddr::from(([127, 0, 0, 1], 9));
    let ticket = loop {
        host.poll(unheard).expect("poll");
        if let Some(ticket) = ticket.get() {
            break ticket;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no ticket");
        sleep(Duration::from_millis(5));
    };

    let (internet, to_host) = Internet::join(&ticket, Relays::Off).expect("ticket");
    let mut client = Client::new(Link::over(Box::new(internet)), to_host, names("Bob"), DATA);
    while client.joining() == &Joining::Asking {
        host.poll(unheard).expect("poll");
        client.poll().expect("poll");
        assert!(start.elapsed() < Duration::from_secs(20), "not joined");
        sleep(Duration::from_millis(5));
    }
    assert_eq!(client.joining(), &Joining::Seated(vec![1]));
    assert_eq!(host.roster().players().len(), 2);
}
