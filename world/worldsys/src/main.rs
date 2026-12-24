//! The world kernel as a program. Everything is in the library.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
extern crate alloc;

#[cfg(target_os = "none")]
worldsys::world_kernel!(main);

#[cfg(target_os = "none")]
fn main() -> ! {
    let kernel = alloc::boxed::Box::new(worldsys::bare::Real::new());
    let mut world = match worldsys::World::new(kernel, abi::WBASE as *mut u8) {
        Ok(world) => world,
        Err(why) => panic!("{why}"),
    };
    worldsys::log!(
        "worldsys: a world of {} pages, {} of them free",
        world.pages,
        world.mem.pages.free()
    );
    worldsys::core::run(&mut world)
}

#[cfg(not(target_os = "none"))]
fn main() {} // on an ordinary computer only the tests of the library are built
