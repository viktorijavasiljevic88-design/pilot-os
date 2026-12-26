//! Floor program 0, the owner's screen (contract, section 13.1).
//!
//! The thin half: it waits, reads the gate, the keys and the door's wire,
//! hands them to the library, and draws what the library gives back. Every
//! decision is in the library (lib.rs), which is tested on an ordinary
//! computer.
//!
//! In the images first-light and world-slice nothing arrives on the door's
//! wire. The key G opens the gate without a record (see `View::key`).
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use abi::layout::FRAMEBUFFER;
    use abi::{GATE, GATE_OPEN, GO, KEY, KEYS, LOOK, LOOK_GATE, STATE, UNTIL, W_SCREEN, WorldLook};
    use alloc::boxed::Box;
    use alloc::format;
    use alloc::vec::Vec;
    use screen::font::{Frame, Painter};
    use screen::view::{Do, View};

    rt::program!(main);

    const SECOND: u64 = 1_000_000_000;
    /// The kernel keeps up to 64 codes of the keyboard (section 6).
    const KEYS_AT_ONCE: usize = 64;
    /// So many messages of the door at most before the screen is drawn again.
    const MESSAGES_AT_ONCE: usize = 32;

    fn main() -> ! {
        let info = rt::info();
        let (width, height) = (info.fb_width as usize, info.fb_height as usize);
        let stride = info.fb_stride as usize;
        // In `StartInfo`, `fb` is the address of the framebuffer in this
        // program, the fixed one of section 5.2 (section 4). Another
        // address, or a size that no PC has, means that kernel and screen do
        // not fit together. Stopping (section 7.1) is better than writing
        // over other memory.
        assert!(
            info.fb == FRAMEBUFFER && stride <= 16_384 && height <= 16_384,
            "the kernel gave a screen at {:#x}: {width} x {height} points, {stride} in a line",
            info.fb
        );
        // SAFETY: the kernel maps the framebuffer of the screen program at
        // this address (section 5.2): `fb_height` lines of `fb_stride`
        // points, four bytes each. No other program has it, and this is the
        // only place that makes a reference to it.
        let points =
            unsafe { core::slice::from_raw_parts_mut(FRAMEBUFFER as *mut u32, stride * height) };
        let mut frame = match Frame::new(points, width, stride, info.fb_format) {
            Ok(frame) => frame,
            // Without a picture the owner would be blind. Stop the PC.
            Err(why) => panic!("{why}: {width} x {height} points, {stride} in a line"),
        };
        let mut painter = Painter::new();
        painter.clear(&mut frame);

        let mut view = View::new(info.starts, info.key);
        let mut grid = Box::new([[b' '; 128]; 48]);
        let (mut message, mut todo) = (Vec::new(), Vec::new());
        // The state of the gate in the picture that was drawn last.
        let mut drawn: Option<bool> = None;
        loop {
            // The gate first: G counts only while stopped, so the view must
            // know the state before it gets the keys.
            let mut open = gate_is_open();
            view.gate(open);
            for _ in 0..KEYS_AT_ONCE {
                let Some((code, stops)) = next_key() else {
                    break;
                };
                view.key(code, stops, &mut |to: &mut [u8]| rt::random(to), &mut todo);
                if act(&mut todo) {
                    open = gate_is_open();
                    view.gate(open);
                }
            }
            for _ in 0..MESSAGES_AT_ONCE {
                if rt::recv(W_SCREEN, &mut message).is_err() {
                    break;
                }
                // A message can ask for something too: GOOK asks for GO (13.1).
                view.msg(&message, &mut todo);
                if act(&mut todo) {
                    open = gate_is_open();
                    view.gate(open);
                }
            }

            // Both clocks of TIME: since the start, and since 1970.
            let now = rt::now();
            view.draw(now, &mut grid);
            painter.paint(&grid, open, &mut frame);
            // One line on COM1 when the state of the gate that was drawn has
            // changed. A test can wait for it before it takes a screenshot.
            if drawn != Some(open) {
                if drawn.is_none() {
                    rt::say(&format!(
                        "first picture drawn: {width} x {height} points, start {}",
                        info.starts
                    ));
                }
                rt::say(if open {
                    "the gate is open"
                } else {
                    "the gate is closed"
                });
                drawn = Some(open);
            }
            // Sleep until a key, a change of the gate, a message of the door,
            // or the next full second, when the clock in the bottom row moves.
            rt::wait(
                KEYS | GATE | abi::msg(W_SCREEN) | UNTIL,
                (now.0 / SECOND + 1) * SECOND,
            );
        }
    }

    /// Does what the view asked for. Returns true if GO was called: the
    /// caller then looks at the gate again.
    fn act(todo: &mut Vec<Do>) -> bool {
        let mut went = false;
        for what in todo.drain(..) {
            match what {
                Do::Go(stops) => {
                    go(stops);
                    went = true;
                }
                // So far the only message is SHOW, once, into an empty wire.
                // Whoever builds more must let a message wait for `room`.
                Do::Msg(m) => {
                    if let Err(error) = rt::send(W_SCREEN, &m) {
                        rt::say(&format!("a message for the door is lost: error {error}"));
                    }
                }
            }
        }
        went
    }

    /// Asks the kernel whether the gate is open (LOOK at the gate, section 7).
    fn gate_is_open() -> bool {
        let mut look = WorldLook {
            state: 0,
            vector: 0,
            error: 0,
            addr: 0,
            rip: 0,
        };
        // SAFETY: the kernel writes one `WorldLook` to the address it gets.
        let (result, _) = unsafe { rt::call(LOOK, LOOK_GATE, &raw mut look as u64, 0) };
        // A strip that guesses the state of the gate would be worse than none.
        assert!(
            result == 0,
            "the kernel does not let the screen look at the gate: error {}",
            result as i64
        );
        look.state == GATE_OPEN
    }

    /// The next code of the keyboard and the `stops` that came with it.
    fn next_key() -> Option<(u8, u32)> {
        // SAFETY: the call touches no memory.
        let (code, stops) = unsafe { rt::call(KEY, 0, 0, 0) };
        // A code is one byte. Anything else is EMPTY or another error.
        u8::try_from(code).ok().map(|code| (code, stops as u32))
    }

    /// Asks the kernel to open the gate for the key G that came with `stops`.
    fn go(stops: u32) {
        // SAFETY: the call touches no memory.
        let (result, _) = unsafe { rt::call(GO, u64::from(stops), 0, 0) };
        // If it worked, the main loop sees the open gate and says so.
        match result as i64 {
            0 => {}
            STATE => rt::say("G: F12 was pressed after it, so the gate stays closed"),
            error => rt::say(&format!(
                "G: the kernel did not open the gate: error {error}"
            )),
        }
    }
}

/// On an ordinary computer (`cargo test`) there is no program: only the
/// library half of this crate is built and tested there.
#[cfg(not(target_os = "none"))]
fn main() {}
