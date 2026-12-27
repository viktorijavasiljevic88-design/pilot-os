//! The connections of the senders (contract, 13.4): TCP/IP, names and
//! addresses, without any kernel call.
//!
//! Each sender has a wire and one connection at a time. It says OPEN, then
//! bytes go both ways, and SHUT ends it. All answers carry the id of the
//! OPEN. A part is taken from one side only when the other side has room, so
//! nothing piles up here.
//!
//! This program is not trusted, and what it carries is encrypted. The worst
//! that a fault here can do is that nothing arrives.

use abi::kinds::net as kind;
use abi::{MSG_MAX, NET, SENDER};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};
use rt::{Get, Put};
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::Device;
use smoltcp::socket::dns::{GetQueryResultError, QueryHandle};
use smoltcp::socket::{dhcpv4, dns, tcp};
use smoltcp::time::{Duration, Instant};
use smoltcp::wire::{DnsQueryType, EthernetAddress, IpAddress, IpCidr};

/// Each of them has a wire of its own to this program.
pub const SENDERS: usize = (NET - SENDER) as usize;

const SECOND: u64 = 1_000_000_000;
/// So long a step on the way to the server may take. The sender itself waits for 20 s.
const PATIENCE: u64 = 10 * SECOND;
/// So long a connection gets to say goodbye, and so many of them at once.
const GOODBYE: u64 = 3 * SECOND;
const LEAVING_MOST: usize = 16;
/// What the other side may send before it hears that it has arrived. It limits
/// the speed: 256 KB in 50 ms are 5 MB/s.
const COMES: usize = 256 * 1024;
const GOES: usize = 64 * 1024;
/// So many bytes at most go into one message.
const PART_MOST: usize = 16 * 1024;

/// The wires to the senders.
pub trait Wires {
    /// `false`: there is no room now.
    fn send(&mut self, n: usize, m: &[u8]) -> bool;
    /// `false`: nothing is there.
    fn recv(&mut self, n: usize, to: &mut Vec<u8>) -> bool;
}

/// What there is to wait for.
#[derive(Default)]
pub struct Wish {
    /// The next thing that has to be done, in ns since the start.
    pub until: Option<u64>,
    /// A message of this sender could be taken, or one for it has found no room.
    pub msg: [bool; SENDERS],
    pub room: [bool; SENDERS],
}

/// How far the connection of a sender is.
enum Step {
    /// There is none, or its end is known on both sides.
    Free,
    /// It cannot begin before this PC has an address.
    Asked(Goal),
    /// A name server is asked for the address, and then this port is taken.
    Names(QueryHandle, u16),
    Connects(SocketHandle),
    Stands(SocketHandle),
}

struct Goal {
    host: String,
    port: u16,
    addr: Option<SocketAddrV4>,
}

struct Way {
    /// The id of the OPEN.
    id: u32,
    step: Step,
    /// When this step has begun.
    since: u64,
    /// Bytes for the server that its connection has no room for yet.
    goes: Vec<u8>,
    /// A message for the sender that its wire has no room for yet.
    says: Vec<u8>,
}

pub struct Stack {
    face: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    has_address: bool,
    /// Each connection gets another port of this PC.
    port: u16,
    ways: [Way; SENDERS],
    /// Connections that say goodbye, the oldest first, and until when they may.
    leaving: Vec<(SocketHandle, u64)>,
    message: Vec<u8>,
}

fn time(now: u64) -> Instant {
    Instant::from_micros((now / 1000) as i64)
}

impl Stack {
    /// `mac` is the address of the card, `random` decides about ports and numbers.
    pub fn new(device: &mut impl Device, mac: [u8; 6], random: u64, now: u64) -> Stack {
        let mut config = Config::new(EthernetAddress(mac).into());
        config.random_seed = random;
        let mut dhcp = dhcpv4::Socket::new();
        let mut retry = dhcp.get_retry_config();
        (retry.discover_timeout, retry.initial_request_timeout) =
            (Duration::from_secs(1), Duration::from_secs(1));
        dhcp.set_retry_config(retry);
        let mut sockets = SocketSet::new(Vec::new());
        Stack {
            face: Interface::new(config, device, time(now)),
            dhcp: sockets.add(dhcp),
            dns: sockets.add(dns::Socket::new(&[], Vec::new())),
            sockets,
            has_address: false,
            port: random as u16,
            ways: [(); SENDERS].map(|()| Way {
                id: 0,
                step: Step::Free,
                since: 0,
                goes: Vec::new(),
                says: Vec::new(),
            }),
            leaving: Vec::new(),
            message: Vec::new(),
        }
    }

    /// Does everything that can be done now.
    pub fn turn(&mut self, now: u64, device: &mut impl Device, wires: &mut impl Wires) -> Wish {
        loop {
            self.face.poll(time(now), device, &mut self.sockets);
            self.learn_address();
            self.leave(now);
            let mut moved = false;
            for n in 0..SENDERS {
                moved |= self.serve(n, now, wires);
            }
            if !moved {
                break;
            }
        }
        let mut wish = Wish::default();
        for (n, way) in self.ways.iter().enumerate() {
            (wish.msg[n], wish.room[n]) = (way.goes.is_empty(), !way.says.is_empty());
        }
        let next = self.face.poll_delay(time(now), &self.sockets);
        let next = next.map(|delay| now + delay.total_micros() * 1000 + 999);
        let steps = self.ways.iter().filter(|way| way.is_on_the_way());
        let steps = steps.map(|way| way.since + PATIENCE);
        let ends = self.leaving.iter().map(|(_, until)| *until);
        wish.until = next.into_iter().chain(steps).chain(ends).min();
        wish
    }

    /// The program at the other end of this wire was started again.
    pub fn fresh(&mut self, n: usize) {
        self.drop_way(n);
        let way = &mut self.ways[n];
        way.goes.clear();
        way.says.clear();
    }

    /// Cuts the connection of this sender, or its way there.
    fn drop_way(&mut self, n: usize) {
        match core::mem::replace(&mut self.ways[n].step, Step::Free) {
            Step::Free | Step::Asked(_) => {}
            Step::Names(query, _) => {
                self.sockets
                    .get_mut::<dns::Socket>(self.dns)
                    .cancel_query(query);
            }
            Step::Connects(socket) | Step::Stands(socket) => {
                self.sockets.get_mut::<tcp::Socket>(socket).abort();
                self.leaving.push((socket, 0));
            }
        }
    }

    /// The router of the network says which address this PC has, and who knows names.
    fn learn_address(&mut self) {
        let Some(event) = self.sockets.get_mut::<dhcpv4::Socket>(self.dhcp).poll() else {
            return;
        };
        self.face.update_ip_addrs(|all| all.clear());
        self.face.routes_mut().remove_default_ipv4_route();
        self.has_address = false;
        if let dhcpv4::Event::Configured(config) = event {
            // There is room for one of each.
            self.face
                .update_ip_addrs(|all| _ = all.push(IpCidr::Ipv4(config.address)));
            if let Some(router) = config.router {
                let _ = self.face.routes_mut().add_default_ipv4_route(router);
            }
            let names: Vec<IpAddress> = config.dns_servers.iter().map(|a| (*a).into()).collect();
            let dns = self.sockets.get_mut::<dns::Socket>(self.dns);
            dns.update_servers(&names);
            self.has_address = true;
        }
    }

    /// Forgets the connections that have said goodbye, and cuts those that take too long.
    fn leave(&mut self, now: u64) {
        let sockets = &mut self.sockets;
        // A server that never answers a goodbye must not fill the memory.
        let too_many = self.leaving.len().saturating_sub(LEAVING_MOST);
        for (oldest, _) in self.leaving.drain(..too_many) {
            sockets.remove(oldest);
        }
        self.leaving.retain_mut(|(handle, until)| {
            let socket = sockets.get_mut::<tcp::Socket>(*handle);
            // Without a server it has nothing more to say, also no "cut".
            let gone = socket.state() == tcp::State::TimeWait || socket.remote_endpoint().is_none();
            if gone || *until != 0 && now >= *until + GOODBYE {
                sockets.remove(*handle);
                return false;
            }
            if *until == 0 {
                *until = now + GOODBYE;
            } else if now >= *until {
                socket.abort();
            }
            true
        });
    }

    /// Some work for this sender. `false`: there is nothing to do now.
    fn serve(&mut self, n: usize, now: u64, wires: &mut impl Wires) -> bool {
        let way = &mut self.ways[n];
        let said = !way.says.is_empty() && wires.send(n, &way.says);
        if said {
            way.says.clear();
        }
        let sent = self.pour(n);
        // One message at a time, so a sender that does not read holds up its server.
        let moved = self.ways[n].says.is_empty() && self.go_on(n, now);
        self.take(n, now, wires) | moved | sent | said
    }

    /// Gives the bytes of a sender to its connection, as far as it has room.
    fn pour(&mut self, n: usize) -> bool {
        let way = &mut self.ways[n];
        let Step::Stands(socket) = way.step else {
            return false;
        };
        let socket = self.sockets.get_mut::<tcp::Socket>(socket);
        // If it is closed for us, nobody will ever read these bytes.
        let sent = socket.send_slice(&way.goes).unwrap_or(way.goes.len());
        way.goes.drain(..sent);
        sent > 0
    }

    /// Looks whether the connection has come further.
    fn go_on(&mut self, n: usize, now: u64) -> bool {
        let way = &mut self.ways[n];
        let late = now >= way.since + PATIENCE;
        match way.step {
            Step::Asked(_) if self.has_address => {
                let step = core::mem::replace(&mut way.step, Step::Free);
                let step = match step {
                    Step::Asked(goal) => self.begin(&goal),
                    step => Ok(step),
                };
                self.next(n, now, step);
            }
            Step::Asked(_) if late => self.fails(n, "this PC has got no address in its network"),
            Step::Names(query, port) => {
                let dns = self.sockets.get_mut::<dns::Socket>(self.dns);
                let first = match dns.get_query_result(query) {
                    Err(GetQueryResultError::Pending) if late => {
                        self.fails(n, "no name server answers");
                        return true;
                    }
                    Err(GetQueryResultError::Pending) => return false,
                    Err(GetQueryResultError::Failed) => Err("no name server knows this name"),
                    Ok(all) => all.first().copied().ok_or("this name has no address"),
                };
                let step =
                    first.and_then(|IpAddress::Ipv4(ip)| self.connect(SocketAddrV4::new(ip, port)));
                self.next(n, now, step);
            }
            Step::Connects(handle) => {
                let socket = self.sockets.get::<tcp::Socket>(handle);
                if socket.state() == tcp::State::Closed {
                    self.fails(n, "the server takes no connection");
                } else if socket.may_send() {
                    way.step = Step::Stands(handle);
                    way.says = Put::new(kind::OPENED, way.id).u8(1).str(b"").done();
                } else if late {
                    self.fails(n, "the server does not answer");
                } else {
                    return false;
                }
            }
            Step::Stands(handle) => {
                let socket = self.sockets.get_mut::<tcp::Socket>(handle);
                if socket.can_recv() {
                    let part = socket.recv(|data| {
                        let part = Vec::from(&data[..data.len().min(PART_MOST)]);
                        (part.len(), part)
                    });
                    way.says = Put::new(kind::IN, way.id)
                        .str(&part.unwrap_or_default())
                        .done();
                } else if !socket.may_recv() {
                    // The other side has closed, or somebody has cut the line.
                    way.says = Put::new(kind::CLOSED, way.id).done();
                    way.step = Step::Free;
                    self.goodbye(handle, now);
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    /// The next step of a sender, or why there is none.
    fn next(&mut self, n: usize, now: u64, step: Result<Step, &str>) {
        self.ways[n].step = Step::Free; // what was there is over
        match step {
            Ok(step) => (self.ways[n].step, self.ways[n].since) = (step, now),
            Err(why) => self.fails(n, why),
        }
    }

    /// Takes the next message of this sender. `false`: none is there, or it has to wait.
    fn take(&mut self, n: usize, now: u64, wires: &mut impl Wires) -> bool {
        if !self.ways[n].goes.is_empty() || !wires.recv(n, &mut self.message) {
            return false;
        }
        let message = core::mem::take(&mut self.message);
        if let Some((what, id, get)) = Get::open(&message) {
            self.message_of(n, what, id, get, now);
        }
        self.message = message;
        true
    }

    fn message_of(&mut self, n: usize, what: u16, id: u32, mut get: Get, now: u64) -> Option<()> {
        if what == kind::OPEN {
            let host = String::from(str::from_utf8(get.str(MSG_MAX)?).ok()?);
            let port = get.u16()?;
            let addr = str::from_utf8(get.str(MSG_MAX)?).ok()?.parse().ok();
            get.end()?;
            self.fresh(n);
            let way = &mut self.ways[n];
            (way.id, way.since) = (id, now);
            way.step = Step::Asked(Goal { host, port, addr });
            return Some(());
        }
        let way = &mut self.ways[n];
        if id != way.id {
            return None;
        }
        match (what, &way.step) {
            (kind::OUT, Step::Stands(_)) => way.goes = Vec::from(get.str(MSG_MAX)?),
            (kind::SHUT, Step::Stands(socket)) => {
                let socket = *socket;
                way.step = Step::Free;
                self.goodbye(socket, now);
            }
            (kind::SHUT, _) => self.drop_way(n),
            _ => {}
        }
        Some(())
    }

    /// Closes a connection. What stands in it still goes out.
    fn goodbye(&mut self, socket: SocketHandle, now: u64) {
        self.sockets.get_mut::<tcp::Socket>(socket).close();
        self.leaving.push((socket, now + GOODBYE));
    }

    /// The first step to a server, now that this PC has an address.
    fn begin(&mut self, goal: &Goal) -> Result<Step, &'static str> {
        let literal = goal.host.parse::<Ipv4Addr>().ok();
        let literal = literal.map(|ip| SocketAddrV4::new(ip, goal.port));
        if let Some(addr) = goal.addr.or(literal) {
            return self.connect(addr);
        }
        let dns = self.sockets.get_mut::<dns::Socket>(self.dns);
        let query = dns.start_query(self.face.context(), &goal.host, DnsQueryType::A);
        let query = query.map_err(|_| "this cannot be the name of a server")?;
        Ok(Step::Names(query, goal.port))
    }

    fn connect(&mut self, to: SocketAddrV4) -> Result<Step, &'static str> {
        let room = |bytes| tcp::SocketBuffer::new(vec![0; bytes]);
        let mut socket = tcp::Socket::new(room(COMES), room(GOES));
        // The sender gives whole pieces, so nothing is gained by waiting for more.
        socket.set_nagle_enabled(false);
        self.port = self.port.wrapping_add(1);
        let port = 0xC000 | self.port;
        let to = (IpAddress::from(*to.ip()), to.port());
        let begun = socket.connect(self.face.context(), to, port);
        begun.map_err(|_| "there is no way to the address of the server")?;
        Ok(Step::Connects(self.sockets.add(socket)))
    }

    /// There will be no connection. The sender hears why.
    fn fails(&mut self, n: usize, why: &str) {
        self.drop_way(n);
        let way = &mut self.ways[n];
        way.says = Put::new(kind::OPENED, way.id)
            .u8(0)
            .str(why.as_bytes())
            .done();
    }
}

impl Way {
    /// It has begun a step that must not take too long.
    fn is_on_the_way(&self) -> bool {
        matches!(
            self.step,
            Step::Asked(_) | Step::Names(..) | Step::Connects(_)
        )
    }
}
