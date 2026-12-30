<div align="center">

<img src="assets/io.github.copypasteuser.taskotto.png" alt="Taskotto application icon" width="88">

# Taskotto

**A Linux task manager that fits your desktop.**

Written in Rust (egui), with four desktop looks and your own RicePack designs. Follows the rice of
[RiceBowl](https://github.com/CopyPasteUser/Ricebowl) and works fine without it. No root daemon.

[Features](#what-you-get) · [Install](#install) · [Screenshots](SCREENSHOT_GALLERY.md) ·
[RicePack guide](RICEPACK_FORMAT.md) · [Release v1.2.0](https://github.com/CopyPasteUser/Taskotto/releases/tag/v1.2.0)

**Linux** · **X11 and Wayland** · **MIT licensed**

</div>

| Cobalt | Luna |
| :---: | :---: |
| [![Taskotto in the Cobalt look](docs/screenshots/windows10.png)](docs/screenshots/windows10.png) | [![Taskotto in the Luna look](docs/screenshots/luna.png)](docs/screenshots/luna.png) |
| **Meridian (macOS-like)** | **Phantom** |
| [![Taskotto in the Meridian look](docs/screenshots/macos.png)](docs/screenshots/macos.png) | [![Taskotto in the Phantom look](docs/screenshots/phantom.png)](docs/screenshots/phantom.png) |

<sub>Captures of the running app under RiceBowl, 22 December 2026, in an isolated test session.</sub>

## What you get

- **Manage processes:** CPU, RAM and I/O, search, sorting, tree view and safe process actions that
  notice when a PID was reused.
- **Monitor Linux:** per-core CPU, memory, disk, network, pressure (PSI), GPU usage where the
  driver reports it, and battery sensors.
- **Inspect details:** cgroups, on-demand PSS, bounded history and CSV/JSON exports.
- **Make it yours:** TOML RicePacks, a layout editor and live theme reload.
- **Keep it efficient:** adjustable refresh, an optional low-overhead mode and no background service.
- **English and German**, chosen from your session language.

Four older looks (Windows 98, Windows 7, Frutiger Aero and ChromeOS) are no longer offered in the
picker but still start with `--theme`. The [gallery](SCREENSHOT_GALLERY.md) has 55 captures,
including these looks and custom dashboards.

## Install

Requires Linux, **Rust 1.88+**, and an X11 or Wayland session with OpenGL. To install the latest source version:

```bash
git clone https://github.com/CopyPasteUser/Taskotto.git
cd Taskotto
bash install.sh
```

`install.sh` installs Taskotto for your user and adds its application-menu entry and icon. To update later, run from your Taskotto directory:

```bash
git pull --ff-only
bash install.sh
```

## Run and customize

```bash
taskotto --theme phantom
taskotto --snapshot --json
taskotto --check-ricepack examples/ricepacks/sea-glass.toml
taskotto --ricepack examples/ricepacks/sea-glass.toml
```

Run directly from source with `cargo run --release`, or select a RiceBowl-inspired style using `RICEBOWL_RICE=luna taskotto`. RicePacks are data-only and session overrides do not overwrite your saved theme. Process actions require confirmation and your normal Linux permissions.

## Status

`v1.2.0` is the current stable release (30 December 2026). It adds GPU usage to every look and
readable sizes to the Luna, Windows 98 and Windows 7 looks. Checks on more desktops and hardware, and GUI memory benchmarks, are
[still open](QA.md).

## Develop

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

[Performance & benchmarks](PERFORMANCE.md) · [Hardware QA](QA.md) · [Roadmap](ROADMAP.md) · [1.0.0 release notes](RELEASE_1_0_0.md) · [Changelog](CHANGELOG.md) · [MIT License](LICENSE)

## Riceware

Taskotto is part of the Riceware suite for [RiceBowl](https://github.com/CopyPasteUser/Ricebowl):
[RiceField](https://github.com/CopyPasteUser/Ricefield) · [Ricepaper](https://github.com/CopyPasteUser/Ricepaper) · [RiceView](https://github.com/CopyPasteUser/Riceview) ·
[RiceCalc](https://github.com/CopyPasteUser/Ricecalc) · [RiceBale](https://github.com/CopyPasteUser/Ricebale) · [RiceSack](https://github.com/CopyPasteUser/Ricesack)

Taskotto is independent of Microsoft, Apple and Google.
