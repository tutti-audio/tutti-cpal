# Contributing

## What belongs here

The callback between a graph and a device. Which device to open, what to do when one goes, and
the transport are the app's.

`tutti-audio-device` has all of it that is the same for every kind of device, and names no audio
library. `tutti-cpal` has only what cpal does its own way: devices, settings, formats and errors.
Another kind of device is another crate beside it.

## Checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --locked
cargo deny check
ci/check-revisions.sh Cargo.lock
```

`--all-features` needs the development libraries of every host; `.github/workflows/ci.yml`
lists them and says which features it builds where.

CI opens no sound card, and neither do the tests: they drive a fake device over cpal's
`custom` host. They are in `tutti-cpal` and test both crates together. Examples in the documentation that need a device are `no_run`, so they are
compiled and not started.

## Dependencies

The sibling tutti-audio repositories are git dependencies, pinned by revision. `Cargo.lock`
takes one revision of each repository, or the types do not unify; `ci/check-revisions.sh`
checks it.

The `[dependencies]` block in the README of `tutti-cpal` names the revisions of tutti-nodes and tutti-units. Move
them together with the ones in `Cargo.toml`. The Rust examples of the READMEs are compiled by
`cargo test`; the `[dependencies]` block is not checked.

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## Releasing

The sibling crates are git dependencies until they are published, and crates.io refuses a
crate with a git dependency, so those of tutti-units, tutti-buffers, tutti-rt, tutti-graph and
tutti-nodes are published first, and `tutti-audio-device` before `tutti-cpal`.
