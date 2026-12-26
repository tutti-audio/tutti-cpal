#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

#[cfg(not(target_has_atomic = "64"))]
compile_error!(
    "tutti-cpal needs native 64-bit atomics: it runs a graph in a device's callback and \
     reads its counts from another thread. There is no pure form of it: code with no audio \
     thread calls Renderer::render itself."
);

mod error;
mod events;
mod format;
mod guard;
mod home;
mod input;
mod output;
mod routing;
mod stall;
mod status;

pub use error::{OpenError, OpenErrorKind, StopError};
pub use events::Event;
pub use input::Input;
pub use output::Output;
pub use routing::Routing;
pub use stall::StallTimer;
pub use status::{InputStatus, Status};

/// The devices, hosts and stream settings in this crate's signatures.
pub use cpal;
/// The channel counts in this crate's signatures.
pub use tutti_buffers;
/// The `Renderer`, node keys and units in this crate's signatures.
pub use tutti_graph;
/// The `InletWriter` in this crate's signatures.
pub use tutti_nodes_inlet;
/// The `Notifier` in this crate's signatures.
pub use tutti_rt_notify;
/// The `Instant` in this crate's signatures.
pub use web_time;
