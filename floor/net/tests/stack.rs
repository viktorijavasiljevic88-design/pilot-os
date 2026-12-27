//! The connections of the senders in a played network (contract, 13.4): a
//! router that gives addresses and knows names, and a few servers. The line
//! between them can lose, double and swap what goes over it.

use abi::MSG_MAX;
use abi::kinds::net as kind;
use net::stack::{SENDERS, Stack, Wires, Wish};
use rt::{Get, Put};
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{tcp, udp};
use smoltcp::time::{Duration, Instant};
use smoltcp::wire::{
    DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, IpCidr, IpEndpoint, Ipv4Address,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

const MS: u64 = 1_000_000;
const SECOND: u64 = 1000 * MS;
const ROUTER: Ipv4Address = Ipv4Address::new(10, 0, 2, 2);
const ME: Ipv4Address = Ipv4Address::new(10, 0, 2, 15);
/// The room of a wire in one direction (section 6).
const ROOM: usize = 131_088;

/// Always the same numbers for the same seed.
#[derive(Clone)]
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// One direction of the line.
type Frames = Rc<RefCell<VecDeque<Vec<u8>>>>;

/// One end of the line. Of 100 frames that it sends, so many are lost, doubled, or come too early.
struct End {
    came: Frames,
    goes: Frames,
    bad: u64,
    random: Random,
}

struct Came(Vec<u8>);
struct Goes<'a>(&'a mut End);

impl RxToken for Came {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl TxToken for Goes<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut frame = vec![0; len];
        let result = f(&mut frame);
        let (bad, luck) = (self.0.bad, self.0.random.below(300));
        let mut goes = self.0.goes.borrow_mut();
        match luck {
            n if n < bad => {}
            n if n < 2 * bad => goes.extend([frame.clone(), frame]),
            n if n < 3 * bad => {
                let at = goes.len().saturating_sub(2);
                goes.insert(at, frame);
            }
            _ => goes.push_back(frame),
        }
        result
    }
}

impl Device for End {
    type RxToken<'a> = Came;
    type TxToken<'a> = Goes<'a>;

    fn receive(&mut self, _: Instant) -> Option<(Came, Goes<'_>)> {
        let frame = self.came.borrow_mut().pop_front()?;
        Some((Came(frame), Goes(self)))
    }

    fn transmit(&mut self, _: Instant) -> Option<Goes<'_>> {
        Some(Goes(self))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut all = DeviceCapabilities::default();
        (all.medium, all.max_transmission_unit) = (Medium::Ethernet, 1514);
        all
    }
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n as u32)
        .map(|i| (i % 251) as u8 ^ (i >> 10) as u8)
        .collect()
}

/// What a server does. It stands on the port with this number.
const ECHOES: u16 = 443; // sends everything back, and closes after a "."
const GIVES: u16 = 444; // sends a megabyte and closes
const CUTS: u16 = 445; // cuts the connection when something comes
const HOLDS: u16 = 446; // takes everything and says nothing
const NOBODY: u16 = 447;
const MEGABYTE: usize = 1 << 20;

/// The router, which is also all servers.
struct Outside {
    line: End,
    face: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    /// Each with its port, how much it has sent, and since when it has only its end to send.
    servers: Vec<(SocketHandle, u16, usize, Option<Instant>)>,
    gives_addresses: bool,
    knows_names: bool,
    /// So many bytes came to HOLDS.
    held: usize,
    megabyte: Vec<u8>,
}

impl Outside {
    fn new(mut line: End) -> Outside {
        let config = Config::new(EthernetAddress([2, 0, 0, 0, 0, 1]).into());
        let mut face = Interface::new(config, &mut line, Instant::ZERO);
        face.update_ip_addrs(|all| all.push(IpCidr::new(ROUTER.into(), 24)).unwrap());
        let mut sockets = SocketSet::new(Vec::new());
        let mut udp = |port| {
            let room =
                || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 16], vec![0; 16_384]);
            let mut socket = udp::Socket::new(room(), room());
            socket.bind(port).unwrap();
            sockets.add(socket)
        };
        let (dhcp, dns) = (udp(67), udp(53));
        let mut servers = Vec::new();
        for port in [ECHOES, GIVES, CUTS, HOLDS].repeat(6) {
            let room = || tcp::SocketBuffer::new(vec![0; 65_535]);
            servers.push((sockets.add(tcp::Socket::new(room(), room())), port, 0, None));
        }
        Outside {
            line,
            face,
            sockets,
            dhcp,
            dns,
            servers,
            gives_addresses: true,
            knows_names: true,
            held: 0,
            megabyte: pattern(MEGABYTE),
        }
    }

    fn turn(&mut self, at: Instant) {
        self.face.poll(at, &mut self.line, &mut self.sockets);
        self.give_addresses();
        self.give_names();
        for (handle, port, sent, end) in &mut self.servers {
            let socket = self.sockets.get_mut::<tcp::Socket>(*handle);
            if !socket.is_open() {
                socket.listen(*port).unwrap();
                *sent = 0;
            }
            match *port {
                ECHOES if socket.can_recv() => {
                    let mut end = false;
                    let room = socket.send_capacity() - socket.send_queue();
                    let data = socket.recv(|data| {
                        let n = data.len().min(room);
                        (n, data[..n].to_vec())
                    });
                    let data = data.unwrap();
                    end |= data.last() == Some(&b'.');
                    socket.send_slice(&data).unwrap();
                    if end {
                        socket.close();
                    }
                }
                GIVES if socket.may_send() => {
                    *sent += socket.send_slice(&self.megabyte[*sent..]).unwrap();
                    if *sent == MEGABYTE {
                        socket.close();
                    }
                }
                CUTS if socket.can_recv() => socket.abort(),
                HOLDS if socket.can_recv() => {
                    self.held += socket.recv(|data| (data.len(), data.len())).unwrap();
                }
                _ => {}
            }
            // smoltcp 0.14.0 as a server: if its last packet is lost and three equal answers
            // come, it never sends that one again. So here it cuts after a while. In
            // net the time for the goodbye does the same.
            if socket.state() != tcp::State::FinWait1 || socket.send_queue() > 0 {
                *end = None;
            } else if at > *end.get_or_insert(at) + Duration::from_secs(10) {
                socket.abort();
            }
            // Whoever closes gets the same back.
            if socket.state() == tcp::State::CloseWait {
                socket.close();
            }
        }
        self.face.poll(at, &mut self.line, &mut self.sockets);
    }

    /// No server has a connection now.
    fn has_no_guest(&self) -> bool {
        let mut all = self.servers.iter();
        all.all(|(handle, ..)| !self.sockets.get::<tcp::Socket>(*handle).is_active())
    }

    fn give_addresses(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket>(self.dhcp);
        while let Ok((data, _)) = socket.recv() {
            let asked = DhcpPacket::new_checked(data).unwrap();
            let asked = DhcpRepr::parse(&asked).unwrap();
            let message_type = match asked.message_type {
                _ if !self.gives_addresses => continue,
                DhcpMessageType::Discover => DhcpMessageType::Offer,
                DhcpMessageType::Request => DhcpMessageType::Ack,
                _ => continue,
            };
            let answer = DhcpRepr {
                message_type,
                transaction_id: asked.transaction_id,
                secs: 0,
                client_hardware_address: asked.client_hardware_address,
                client_ip: Ipv4Address::UNSPECIFIED,
                your_ip: ME,
                server_ip: ROUTER,
                router: Some(ROUTER),
                subnet_mask: Some(Ipv4Address::new(255, 255, 255, 0)),
                relay_agent_ip: Ipv4Address::UNSPECIFIED,
                broadcast: true,
                requested_ip: None,
                client_identifier: None,
                server_identifier: Some(ROUTER),
                parameter_request_list: None,
                dns_servers: Some([ROUTER].into_iter().collect()),
                max_size: None,
                lease_duration: Some(3600),
                renew_duration: None,
                rebind_duration: None,
                additional_options: &[],
            };
            let mut bytes = vec![0; answer.buffer_len()];
            answer
                .emit(&mut DhcpPacket::new_unchecked(&mut bytes))
                .unwrap();
            let to = IpEndpoint::new(Ipv4Address::BROADCAST.into(), 68);
            socket.send_slice(&bytes, to).unwrap();
        }
    }

    /// Knows only `bank.test`.
    fn give_names(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket>(self.dns);
        while let Ok((data, from)) = socket.recv() {
            if !self.knows_names {
                continue;
            }
            let known = data[12..].starts_with(b"\x04bank\x04test\0");
            let mut answer = data.to_vec();
            answer[2..4].copy_from_slice(&if known { [0x81, 0x80] } else { [0x81, 0x83] });
            if known {
                answer[7] = 1;
                answer.extend(b"\xC0\x0C\0\x01\0\x01\0\0\0\x3C\0\x04");
                answer.extend(ROUTER.octets());
            }
            socket.send_slice(&answer, from.endpoint).unwrap();
        }
    }
}

/// The wires of all senders.
#[derive(Default)]
struct Queues {
    to_net: [VecDeque<Vec<u8>>; SENDERS],
    to_sender: [VecDeque<Vec<u8>>; SENDERS],
}

fn has_room(queue: &VecDeque<Vec<u8>>, more: usize) -> bool {
    queue.iter().map(|m| m.len() + 8).sum::<usize>() + more + 8 <= ROOM
}

impl Wires for Queues {
    fn send(&mut self, n: usize, m: &[u8]) -> bool {
        assert!(m.len() <= MSG_MAX);
        let fits = has_room(&self.to_sender[n], m.len());
        if fits {
            self.to_sender[n].push_back(m.to_vec());
        }
        fits
    }

    fn recv(&mut self, n: usize, to: &mut Vec<u8>) -> bool {
        let m = self.to_net[n].pop_front();
        *to = m.unwrap_or_default();
        !to.is_empty()
    }
}

/// What a sender has heard.
#[derive(Default, Clone, PartialEq, Debug)]
struct Heard {
    opened: Option<Result<(), String>>,
    data: Vec<u8>,
    closed: bool,
}

struct Pc {
    now: u64,
    stack: Stack,
    line: End,
    outside: Outside,
    wires: Queues,
    ids: [u32; SENDERS],
    heard: [Heard; SENDERS],
    /// This sender does not read its wire.
    deaf: [bool; SENDERS],
}

impl Pc {
    fn new(bad: u64, seed: u64) -> Pc {
        let (out, back) = (Frames::default(), Frames::default());
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut end = |came: &Frames, goes: &Frames| End {
            came: came.clone(),
            goes: goes.clone(),
            bad,
            random: Random(random.below(u64::MAX) | 1),
        };
        let mut line = end(&back, &out);
        let outside = Outside::new(end(&out, &back));
        Pc {
            now: 0,
            stack: Stack::new(&mut line, [2, 0, 0, 0, 0, 2], seed, 0),
            line,
            outside,
            wires: Queues::default(),
            ids: [0; SENDERS],
            heard: Default::default(),
            deaf: [false; SENDERS],
        }
    }

    fn open(&mut self, n: usize, host: &str, port: u16, addr: &str) {
        // Ids that no other sender uses, as the door gives them.
        self.ids[n] += SENDERS as u32;
        self.heard[n] = Heard::default();
        let m = Put::new(kind::OPEN, self.ids[n] + n as u32).str(host.as_bytes());
        let m = m.u16(port).str(addr.as_bytes()).done();
        self.wires.to_net[n].push_back(m);
    }

    /// Opens a connection to one of the servers.
    fn connect(&mut self, n: usize, port: u16) {
        self.open(n, "bank.test", 443, &format!("10.0.2.2:{port}"));
    }

    fn out(&mut self, n: usize, data: &[u8]) {
        for part in data.chunks(16_384) {
            let m = Put::new(kind::OUT, self.ids[n] + n as u32).str(part).done();
            self.wires.to_net[n].push_back(m);
        }
    }

    fn shut(&mut self, n: usize) {
        let m = Put::new(kind::SHUT, self.ids[n] + n as u32).done();
        self.wires.to_net[n].push_back(m);
    }

    /// The door wipes a sender. The kernel empties its wires.
    fn wipe(&mut self, n: usize) {
        self.wires.to_net[n].clear();
        self.wires.to_sender[n].clear();
        self.heard[n] = Heard::default();
        self.stack.fresh(n);
    }

    /// One turn of everybody. Then the time goes on until somebody has something to do.
    fn turn(&mut self) {
        let wish = self.stack.turn(self.now, &mut self.line, &mut self.wires);
        self.outside
            .turn(Instant::from_micros((self.now / 1000) as i64));
        for n in 0..SENDERS {
            while !self.deaf[n]
                && let Some(m) = self.wires.to_sender[n].pop_front()
            {
                self.hears(n, &m);
            }
        }
        let next = self.outside.face.poll_delay(
            Instant::from_micros((self.now / 1000) as i64),
            &self.outside.sockets,
        );
        let next = next.map(|delay| self.now + delay.total_micros() * 1000);
        let busy = !self.line.came.borrow().is_empty() || self.is_wanted(&wish);
        self.now = match (wish.until.into_iter().chain(next).min(), busy) {
            (Some(next), false) => next.clamp(self.now + MS / 10, self.now + SECOND),
            _ => self.now + MS / 10,
        };
    }

    /// What the real program would wake up for.
    fn is_wanted(&self, wish: &Wish) -> bool {
        (0..SENDERS).any(|n| {
            wish.msg[n] && !self.wires.to_net[n].is_empty()
                || wish.room[n] && has_room(&self.wires.to_sender[n], MSG_MAX)
        })
    }

    fn hears(&mut self, n: usize, m: &[u8]) {
        let (what, id, mut get) = Get::open(m).unwrap();
        assert_eq!(
            id,
            self.ids[n] + n as u32,
            "a message about another connection"
        );
        let heard = &mut self.heard[n];
        assert!(!heard.closed, "something after the end");
        match what {
            kind::OPENED => {
                assert!(heard.opened.is_none());
                let (ok, why) = (get.u8().unwrap(), get.str(100).unwrap());
                let why = str::from_utf8(why).unwrap().to_string();
                assert_eq!(ok == 1, why.is_empty());
                heard.opened = Some(if ok == 1 { Ok(()) } else { Err(why) });
            }
            kind::IN => {
                assert_eq!(heard.opened, Some(Ok(())));
                heard.data.extend_from_slice(get.str(MSG_MAX).unwrap());
            }
            kind::CLOSED => {
                assert_eq!(heard.opened, Some(Ok(())));
                heard.closed = true;
            }
            _ => panic!("kind {what:#x}"),
        }
        get.end().unwrap();
    }

    /// Goes on until this is true. It must not take longer than this.
    fn until(&mut self, limit: u64, what: &str, good: impl Fn(&Pc) -> bool) {
        let end = self.now + limit;
        while !good(self) {
            assert!(self.now < end, "{what}: not in {} s", limit / SECOND);
            self.turn();
        }
    }

    fn opened(&mut self, n: usize) -> Result<(), String> {
        self.until(20 * SECOND, "opened", |pc| pc.heard[n].opened.is_some());
        self.heard[n].opened.clone().unwrap()
    }
}

#[test]
fn bytes_go_both_ways_and_the_end_is_heard() {
    let mut pc = Pc::new(0, 1);
    for round in 0..3 {
        pc.connect(0, ECHOES);
        assert_eq!(pc.opened(0), Ok(()), "round {round}");
        let mut data = pattern(200_000);
        data.retain(|b| *b != b'.');
        data.push(b'.');
        pc.out(0, &data);
        pc.until(20 * SECOND, "all is back", |pc| pc.heard[0].closed);
        assert!(
            pc.heard[0].data == data,
            "{} bytes of {}",
            pc.heard[0].data.len(),
            data.len()
        );
        pc.shut(0);
    }
}

#[test]
fn a_name_becomes_an_address() {
    let mut pc = Pc::new(0, 2);
    pc.open(1, "bank.test", GIVES, "");
    assert_eq!(pc.opened(1), Ok(()));
    pc.until(60 * SECOND, "a megabyte", |pc| pc.heard[1].closed);
    assert!(pc.heard[1].data == pattern(MEGABYTE));
    // The address itself is good, too.
    pc.open(1, "10.0.2.2", ECHOES, "");
    assert_eq!(pc.opened(1), Ok(()));
}

#[test]
fn why_there_is_no_connection() {
    let no = |why: &str| Err(why.to_string());
    let mut pc = Pc::new(0, 3);
    pc.connect(0, NOBODY);
    assert_eq!(pc.opened(0), no("the server takes no connection"));
    pc.open(0, "news.test", 443, "");
    assert_eq!(pc.opened(0), no("no name server knows this name"));
    for name in ["", "a..b", &"a".repeat(64)] {
        pc.open(0, name, 443, "");
        assert_eq!(
            pc.opened(0),
            no("this cannot be the name of a server"),
            "{name}"
        );
    }
    pc.open(0, "x", 0, "");
    assert_eq!(pc.opened(0), no("no name server knows this name"));
    pc.open(0, "10.0.2.2", 0, "");
    assert_eq!(
        pc.opened(0),
        no("there is no way to the address of the server")
    );
    let begin = pc.now;
    pc.open(0, "bank.test", 443, "10.0.2.77:443");
    assert_eq!(pc.opened(0), no("the server does not answer"));
    assert!((10..12).contains(&((pc.now - begin) / SECOND)));
    pc.outside.knows_names = false;
    pc.open(0, "bank.test", 443, "");
    assert_eq!(pc.opened(0), no("no name server answers"));
    // After all this the way is free for the next one.
    pc.connect(0, ECHOES);
    assert_eq!(pc.opened(0), Ok(()));

    let mut pc = Pc::new(0, 4);
    pc.outside.gives_addresses = false;
    pc.connect(0, ECHOES);
    assert_eq!(
        pc.opened(0),
        no("this PC has got no address in its network")
    );
    // The router comes back.
    pc.outside.gives_addresses = true;
    pc.connect(0, ECHOES);
    assert_eq!(pc.opened(0), Ok(()));
}

#[test]
fn a_cut_line_is_an_end() {
    let mut pc = Pc::new(0, 5);
    pc.connect(2, CUTS);
    assert_eq!(pc.opened(2), Ok(()));
    pc.out(2, b"hello");
    pc.until(5 * SECOND, "the end", |pc| pc.heard[2].closed);
    assert!(pc.heard[2].data.is_empty());
}

#[test]
fn what_stands_in_a_connection_still_goes_out() {
    let mut pc = Pc::new(0, 8);
    pc.connect(0, HOLDS);
    assert_eq!(pc.opened(0), Ok(()));
    pc.out(0, &pattern(100_000));
    pc.shut(0);
    pc.until(20 * SECOND, "everything is there", |pc| {
        pc.outside.held == 100_000
    });
    // The server has heard the goodbye, and the sender nothing more.
    pc.until(SECOND, "the server is free again", |pc| {
        pc.outside.has_no_guest()
    });
    assert!(!pc.heard[0].closed);
}

/// A message about the connection before this one changes nothing.
#[test]
fn old_messages_are_dropped() {
    let mut pc = Pc::new(0, 9);
    pc.connect(0, ECHOES);
    assert_eq!(pc.opened(0), Ok(()));
    let old = pc.ids[0];
    pc.connect(0, HOLDS);
    let new = std::mem::replace(&mut pc.ids[0], old);
    pc.out(0, b"for the server before");
    pc.shut(0);
    pc.ids[0] = new;
    assert_eq!(pc.opened(0), Ok(()));
    pc.ids[0] = old;
    pc.out(0, b"for the server before");
    pc.shut(0);
    pc.ids[0] = new;
    pc.out(0, b"for this one");
    pc.until(5 * SECOND, "the right bytes", |pc| pc.outside.held > 0);
    let end = pc.now + SECOND;
    while pc.now < end {
        pc.turn();
    }
    assert_eq!(pc.outside.held, b"for this one".len());
    assert!(!pc.outside.has_no_guest());
}

/// Nobody reads, so the server must wait. Nothing piles up in between.
#[test]
fn a_deaf_sender_holds_up_its_server() {
    let mut pc = Pc::new(0, 6);
    pc.deaf[0] = true;
    pc.connect(0, GIVES);
    // The other senders do not notice anything.
    pc.connect(1, GIVES);
    pc.until(60 * SECOND, "the other one is done", |pc| {
        pc.heard[1].closed
    });
    let end = pc.now + 5 * SECOND;
    while pc.now < end {
        pc.turn();
    }
    let sent = pc
        .outside
        .servers
        .iter()
        .map(|(_, port, sent, _)| if *port == GIVES { *sent } else { 0 });
    let sent = sent.filter(|sent| *sent != MEGABYTE).max().unwrap();
    assert!((ROOM..600_000).contains(&sent), "{sent}");
    pc.deaf[0] = false;
    pc.until(60 * SECOND, "the rest", |pc| pc.heard[0].closed);
    assert!(pc.heard[0].data == pattern(MEGABYTE));
}

#[test]
fn a_wiped_sender_leaves_nothing_behind() {
    let mut pc = Pc::new(0, 7);
    for round in 0..40 {
        pc.connect(3, [ECHOES, GIVES, HOLDS, NOBODY][round % 4]);
        // It is wiped at another moment each time.
        for _ in 0..round {
            pc.turn();
        }
        pc.wipe(3);
    }
    pc.connect(3, ECHOES);
    assert_eq!(pc.opened(3), Ok(()));
    pc.out(3, b"still here.");
    pc.until(5 * SECOND, "the echo", |pc| pc.heard[3].closed);
    assert_eq!(pc.heard[3].data, b"still here.");
    // When all connections have said goodbye, the next thing to do is far
    // away: the PC asks for its address again after half an hour.
    let end = pc.now + 10 * SECOND;
    while pc.now < end {
        pc.turn();
    }
    let wish = pc.stack.turn(pc.now, &mut pc.line, &mut pc.wires);
    assert!(wish.until > Some(pc.now + 600 * SECOND), "{:?}", wish.until);
}

/// What a sender wants: the bytes that it gives when its connection stands, and those that must come.
struct Want {
    gives: Option<Vec<u8>>,
    gets: Vec<u8>,
}

/// All senders at once, each thing at a random moment, over a bad line.
#[test]
fn a_bad_line() {
    let seeds = std::env::var("SEEDS").unwrap_or("1-12".into());
    let (first, last) = seeds.split_once('-').unwrap();
    for seed in first.parse().unwrap()..=last.parse::<u64>().unwrap() {
        let mut random = Random(seed.wrapping_mul(0xD134_2543_DE82_EF95) | 1);
        let bad = seed % 6; // so many of 100 frames are lost, as many doubled, as many swapped
        let mut pc = Pc::new(bad, seed);
        let mut wants: [Option<Want>; SENDERS] = Default::default();
        let mut done = 0;
        while done < 30 {
            let n = random.below(SENDERS as u64) as usize;
            let luck = random.below(100);
            let heard = &pc.heard[n];
            match &mut wants[n] {
                None if luck < 15 => {
                    pc.connect(n, GIVES);
                    let gets = pattern(MEGABYTE);
                    wants[n] = Some(Want { gives: None, gets });
                }
                None if luck < 30 => {
                    pc.open(n, "bank.test", ECHOES, "");
                    let mut gets = pattern(random.below(100_000) as usize);
                    gets.retain(|b| *b != b'.');
                    gets.push(b'.');
                    wants[n] = Some(Want {
                        gives: Some(gets.clone()),
                        gets,
                    });
                }
                None => {}
                Some(_) if luck == 0 && random.below(10) == 0 => {
                    pc.wipe(n);
                    (wants[n], pc.deaf[n]) = (None, false);
                }
                Some(_) if luck == 1 => pc.deaf[n] = !pc.deaf[n],
                Some(want) if heard.closed => {
                    let (got, gets) = (&heard.data, &want.gets);
                    assert!(got == gets, "seed {seed}: {} of {}", got.len(), gets.len());
                    pc.shut(n);
                    (wants[n], pc.deaf[n], done) = (None, false, done + 1);
                }
                // On a bad line it can take too long. Then nothing has left.
                Some(_) if matches!(heard.opened, Some(Err(_))) => {
                    assert!(bad > 0, "seed {seed}: {:?}", heard.opened);
                    (wants[n], done) = (None, done + 1);
                }
                Some(want) if heard.opened == Some(Ok(())) => {
                    if let Some(data) = want.gives.take() {
                        pc.out(n, &data);
                    }
                }
                Some(_) => {}
            }
            pc.turn();
            assert!(pc.now < 3000 * SECOND, "seed {seed}: only {done} are done");
        }
    }
}
