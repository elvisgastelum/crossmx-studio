# CrossMX Studio

A native desktop app for macOS, Windows and Linux to manage readers that run
[crossmx](https://github.com/elvisgastelum/crossmx-reader) firmware (X3, X4 and
X4 Pro): files, settings, fonts, firmware and screenshots over Wi-Fi or USB, and
reading stats and highlights from the reader and from a crosspoint-sync server.

It is written in Rust with [GPUI](https://gpui.rs) and the
[gpui-kit](https://gpui-kit.com) controls.

Work in progress. What works today:

- Connect: find readers on the same Wi-Fi network, add one by its address or
  its name (such as `crosspoint.local`), and connect to it. The app notices
  when the reader stops answering and connects again when it is back.
- App settings: theme, language and app font, the update check, copying the
  log without addresses, and the licences.

Files, settings, fonts, firmware, screenshots, transfers, sync, stats and
highlights are not done yet.

## Minimum systems

- macOS 15
- Windows 10
- Ubuntu 24.04, on Wayland and on X11

## Build

The Rust version is pinned in `rust-toolchain.toml`; [rustup](https://rustup.rs)
installs it on the first build. Install the packages for your system first.

### macOS

Install full Xcode (not only the Command Line Tools) for the Metal shader
compiler, then select it:

```sh
sudo xcode-select --switch /Applications/Xcode.app/Contents/Developer
```

With only the Command Line Tools, build with run-time shader compilation instead:

```sh
cargo build --features studio-app/runtime-shaders
```

### Windows

Install Visual Studio 2022 or its Build Tools with "Desktop development with
C++" (MSVC and a Windows 10 or 11 SDK, which includes `fxc.exe`) and CMake.
Build from a Developer PowerShell.

### Ubuntu 24.04

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libfreetype-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libx11-xcb-dev libvulkan1 libudev-dev libzstd-dev
```

Native file dialogs need `xdg-desktop-portal`. USB access needs your user in the
`dialout` group, or a udev rule.

### Build and check

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all --check
cargo deny check                 # needs cargo-deny
./scripts/check-ui-deps.sh       # only studio-design and studio-app may use gpui
./scripts/third-party-licences.py  # rewrites the About library list; needs cargo-about 0.9.3
```

## Workspace

| Crate | Purpose |
| --- | --- |
| `studio-protocol` | Reader HTTP client and network discovery |
| `studio-usb` | USB hotplug, serial access and firmware flashing |
| `studio-store` | Local SQLite store |
| `studio-design` | Theme: colors, spacing and typography |
| `studio-app` | The desktop app |
| `studio-fake-reader` | Fake reader server for tests |

UI types stay in `studio-design` and `studio-app`; CI fails when another crate
depends on gpui or the kit. `spikes/` holds experiments outside the workspace.

Pull requests run CI on Windows and Linux. macOS CI runs only by hand:
`gh workflow run macos.yml --ref <branch>`.

## Not in version 1

- Serial file protocol for X3/X4
- OPDS catalog browsing
- EPUB conversion
- Editing highlights, or uploads to sync servers
- Phones
- Signed releases
- Reader plugins
- Stock CrossPoint firmware support

## License

MIT. See [LICENSE](LICENSE).
