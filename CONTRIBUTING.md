# Contributing to tutti-cpal

## What belongs here

The callback between a graph and a device. Which device to open, what to do when one goes, and
the transport are the app's.

## Checks

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --locked
cargo deny check
ci/check-revisions.sh Cargo.lock
```

`--all-features` needs the development libraries of every host; `.github/workflows/ci.yml`
lists them and says which features it builds where.

CI opens no sound card, and neither do the tests: they drive a fake device over cpal's
`custom` host. Examples in the documentation that need a device are `no_run`, so they are
compiled and not started.

## Dependencies

The sibling tutti-audio repositories are git dependencies, pinned by revision. `Cargo.lock`
takes one revision of each repository, or the types do not unify; `ci/check-revisions.sh`
checks it.

The README's `[dependencies]` block names the revisions of tutti-nodes and tutti-units. Move
them together with the ones in `Cargo.toml`. The README's Rust examples are compiled by
`cargo test`; its `[dependencies]` block is not checked.

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## Releasing

The sibling crates are git dependencies until they are published, and crates.io refuses a
crate with a git dependency, so those of tutti-units, tutti-buffers, tutti-rt, tutti-graph and
tutti-nodes are published first.
