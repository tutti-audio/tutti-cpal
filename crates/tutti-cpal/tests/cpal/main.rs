//! `tutti-cpal` against the fake device of [`fake`].

mod config;
mod events;
mod fake;
mod formats;
mod input;
mod microphone;
mod open;
mod realtime;
mod record;
mod resampled;
mod rig;
mod routing;
mod sine;
mod stall;
mod status;
mod stop;
mod transport;

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
