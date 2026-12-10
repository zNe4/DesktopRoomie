# DesktopRoomie

DesktopRoomie is the reusable software foundation for a desktop companion and character simulation. Project Vanilla is its private character implementation; character assets, dialogue, voices, models, and private sensor data belong outside this public repository.

The Rust/X11 host foundation lives in [`experiments/desktop-probe/`](experiments/desktop-probe/). Its default CPU route provides the transparent body, bounded dragging, popup and placement controls without taking typing focus. The host also exposes an opt-in direct presentation API for the separate Spine backend. The synthetic animation and managed Vulkan routes support experiments and verification.

The first supported target is **Openbox 3.6.1 on X11 with Picom v13**, recorded on Archcraft. Other window managers, Wayland, and other desktop platforms are unverified. Rendering needs an alpha-capable X11 visual and compositing; the probe uses RENDER, SHAPE, and RandR monitor discovery.

## Build and run

Build from the repository root with Rust/Cargo installed. Run the desktop commands in the target X11 session.

```sh
cargo build --locked --manifest-path experiments/desktop-probe/Cargo.toml
cargo run --manifest-path experiments/desktop-probe/Cargo.toml -- --duration 30
cargo run --manifest-path experiments/desktop-probe/Cargo.toml -- --diagnose
```

Left click toggles the test color; left drag moves the body. Right press/release opens Above / Normal / Below / Dismiss / Quit. A matching left press/release selects a row; an outside left click dismisses without replay. `--delay 2` delays mapping for a typing-focus check; finite duration provides an exit fallback.

Independent CLI commands control the running instance even when its menu is covered:

- `--bring-top` restores if minimized and establishes Above on the body's existing workspace.
- `--bring-here` moves the same body to the caller's workspace frozen at invocation, preserving its layer and genuine minimization.
- `--recover` composes Bring Here with restoration if needed and Above, confirming local placement and safe input.

These are explicit requests without typing-focus theft or a user-workspace switch. Ordinary workspace changes do not make the body follow automatically. There are no built-in global hotkeys; [optional Openbox bindings](docs/host/OPENBOX.md) remain user-managed. See [Stage-E acceptance](experiments/desktop-probe/M03.3-E-ACCEPTANCE.md) for tested Openbox/X11 behavior and qualifications.

Find source, build and verification entry points in the [code map](docs/CODEMAP.md). The [documentation index](docs/INDEX.md) links the current checkpoint, architecture and acceptance records. Contributors should read [AGENTS.md](AGENTS.md) and the assigned mission before editing.
