//! http.rs: the network seen from inside a world (contract, 8.7).
//!
//! Owner: agent C (with core.rs, proc.rs, hand.rs, calls.rs).
//!
//! Not built in this workflow. What will be here: place number `i` has the
//! address `10.77.0.i`, port 80, and its name in `/etc/hosts`. A program opens
//! a normal connection there and speaks plain HTTP. The world kernel reads
//! one request, sends it to the door as ASK, and passes the answer bytes
//! (PART, END) back.
//!
//! What is here now: the names of the functions, so that the other files and
//! the call table are complete. `socket` is refused with "address family not
//! supported", so no program gets as far as `connect`.
//! That is the rule of 8.5 for every family the world kernel does not have.

use crate::linux::*;
use crate::msg::Get;
use crate::{Res, Tid, World};

#[derive(Default)]
pub struct Http {}

impl Http {
    pub fn new() -> Http {
        Http::default()
    }
}

/// The door has sent its list of places (`w.core.places`). This will write /etc/hosts (8.6).
pub fn places(_w: &mut World) {}

/// PART or END for one of our ASKs. `None` = no ASK with this id is open, the message is dropped.
pub fn message(_w: &mut World, _kind: u16, _id: u32, _get: Get) -> Option<()> {
    None
}

/// The world was put back: an open read fails for its program with
/// "connection reset"; an open send is asked again with `had` (8.2).
pub fn after_put_back(_w: &mut World) {}

pub fn sys_socket(_w: &mut World, _t: Tid, _a: &[u64; 6]) -> Res {
    Err(EAFNOSUPPORT)
}

crate::not_yet!(
    sys_connect,
    sys_getsockopt,
    sys_setsockopt,
    sys_recvfrom,
    sys_sendto,
    sys_bind,
    sys_getsockname,
    sys_recvmsg,
    sys_accept4,
    sys_getpeername,
    sys_listen,
    sys_shutdown,
    sys_socketpair,
);
