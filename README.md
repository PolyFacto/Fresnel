# Fresnel

The in-house 2.5D game engine of **Petit Phare Games**.

Written in Rust, rendering through wgpu: enriched pre-rendered sprites lit with deferred PBR,
isometric-first, Luau gameplay scripting. Targets Windows x64 and Linux.

Documentation: [`docs/`](docs/README.md).

## Build

Requires [rustup](https://rustup.rs/); the pinned toolchain (`rust-toolchain.toml`) is installed automatically.

```sh
cargo build
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

**Status**: early design. Not open source — see [LICENSE](LICENSE).
