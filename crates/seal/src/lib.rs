//! Keys at rest (contract, sections 13.2 and 14.2).
//!
//! The owner types a key, for example a password of a web service, on the
//! screen. The screen seals it at once with the machine key, and only a
//! sender opens it again. The door and the disk only ever hold the sealed
//! form: they can neither read the key nor use it for another server.
//!
//! Sealed form: the 12-byte nonce, then the encrypted key, then the 16-byte
//! tag. The cipher is ChaCha20-Poly1305. The server the key is for is bound
//! to it: with another place, host, port, kind of trust or pin, opening
//! fails.
#![no_std]

extern crate alloc;

use alloc::vec::Vec;
use chacha20poly1305::{AeadInOut, ChaCha20Poly1305, KeyInit};

const NONCE: usize = 12;
const TAG: usize = 16;

/// The server a key is for, as the place says it (10.1).
pub struct To<'a> {
    pub place: u8,
    pub host: &'a str,
    pub port: u16,
    /// 1 = the public web certificates, 2 = the pinned key.
    pub trust: u8,
    pub pin: [u8; 32],
}

/// The bound text of 13.2. It is not secret and not stored; both sides build
/// it again from what they know about the server.
///
/// Its bytes are those of 13.2, one after another: `pilot-key-1` (11
/// bytes), place (1 byte), host (its bytes, without a length), port (2
/// bytes, little-endian), trust (1 byte), pin (32 bytes). Only the host
/// has no fixed length, so two different servers never give the same
/// text.
fn bound(to: &To) -> Vec<u8> {
    let mut text = Vec::with_capacity(12 + to.host.len() + 35);
    text.extend_from_slice(b"pilot-key-1");
    text.push(to.place);
    // The broken build bad_keyhost binds only the place number.
    if !cfg!(feature = "bad_keyhost") {
        text.extend_from_slice(to.host.as_bytes());
        text.extend_from_slice(&to.port.to_le_bytes());
        text.push(to.trust);
        text.extend_from_slice(&to.pin);
    }
    text
}

/// Seals `key` for one server. The nonce must be fresh random bytes every
/// time: the same nonce twice with one machine key gives the keys away.
pub fn seal(machine_key: &[u8; 32], to: &To, nonce: [u8; 12], key: &[u8]) -> Vec<u8> {
    if cfg!(feature = "bad_seal") {
        return key.to_vec();
    }
    let cipher = ChaCha20Poly1305::new(machine_key.into());
    let mut sealed = Vec::with_capacity(NONCE + key.len() + TAG);
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(key);
    let tag = cipher
        .encrypt_inout_detached(&nonce.into(), &bound(to), (&mut sealed[NONCE..]).into())
        .expect("a key is far shorter than the 256 GB the cipher can take");
    sealed.extend_from_slice(&tag);
    sealed
}

/// Opens what `seal` made. `None` if the machine key or anything about the
/// server is different, or if a single bit was changed.
pub fn open(machine_key: &[u8; 32], to: &To, sealed: &[u8]) -> Option<Vec<u8>> {
    if cfg!(feature = "bad_seal") {
        return Some(sealed.to_vec());
    }
    let (nonce, rest) = sealed.split_first_chunk::<NONCE>()?;
    let (body, tag) = rest.split_last_chunk::<TAG>()?;
    let cipher = ChaCha20Poly1305::new(machine_key.into());
    let mut key = body.to_vec();
    // The tag is checked first; only then are the bytes decrypted.
    cipher
        .decrypt_inout_detached(
            &(*nonce).into(),
            &bound(to),
            key.as_mut_slice().into(),
            &(*tag).into(),
        )
        .ok()?;
    Some(key)
}
