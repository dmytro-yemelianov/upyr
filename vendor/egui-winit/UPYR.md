# Why this copy exists

This is `egui-winit` 0.32.3 from crates.io with a changed `Cargo.toml`. The Rust
source is unmodified.

Upyr runs on X11 only on Linux, but the published crate always compiles Wayland
support in, including the KDE blur protocol, which is LGPL-2.1-or-later. Two
settings in the manifest differ:

- `accesskit_winit` is used without its default features, because they enable
  `winit/wayland`. The other defaults stay on, so accessibility keeps working.
- The `clipboard` feature no longer enables `smithay-clipboard`, which is only
  used on a Wayland display. X11 uses `arboard`.

The root `Cargo.toml` selects this copy through `[patch.crates-io]`. That does
not apply to `cargo install upyr` from crates.io, which builds the published
crate.

When updating `eframe`, copy the matching `egui-winit` release here and apply
the same two changes, or delete this directory if upstream no longer needs them.

License: MIT OR Apache-2.0, by Emil Ernerfeldt and the egui contributors.
