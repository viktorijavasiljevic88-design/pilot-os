//! The door of Pilot OS as an add-on for OpenShell.
//!
//! OpenShell runs agents in sandboxes and shows this program every request
//! that is about to leave one. A request that only reads goes on. One that
//! sends something waits until the owner has seen all of it and has typed four
//! digits. Then it leaves once.
//!
//! - `rules.rs`: what the policy says about a place, what is a read, and the
//!   amount in a request.
//! - `door.rs`: what may leave. It reads no clock and no file.
//! - `record.rs`: the file that only grows. What stands there happened.
//! - `hooks.rs`: the interface to OpenShell.
//! - `owner.rs`: the interface to the owner. `show.rs`: text that cannot lie.

pub mod door;
pub mod hooks;
pub mod owner;
pub mod record;
pub mod rules;
pub mod show;

/// OpenShell's interface, made by `build.rs` from its own files.
pub mod openshell {
    #[allow(clippy::all)]
    pub mod extension {
        pub mod v1 {
            tonic::include_proto!("openshell.extension.v1");
        }
    }
    #[allow(clippy::all, deprecated)]
    pub mod middleware {
        pub mod v1 {
            tonic::include_proto!("openshell.middleware.v1");
        }
    }
}
