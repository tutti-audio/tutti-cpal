//! `tutti-cpal` against the fake device of `tutti-cpal-testing`.

mod formats;
mod open;
mod realtime;
mod rig;
mod routing;

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
