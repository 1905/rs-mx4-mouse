# rs-mx4 (RMX4)

Minimalistic, native Rust + GPUI HID++ 2.0 companion, button remapper, and CLI for the **Logitech MX Master 4** (`0x046D:0xB042` / `0xB048`, plus Bolt receiver `0xC548`). Built for macOS first; Linux and Windows builds are available too.

No Electron, no root updater daemon, no telemetry, no account login. Built with native Rust + GPUI (`0.2.2`).

## Download

<p align="center">
  <a href="https://github.com/1905/rs-mx4-mouse/releases/latest/download/RMX4-macos-arm64.dmg"><img alt="Download for macOS (Apple Silicon)" src="https://img.shields.io/badge/Download-macOS%20Apple%20Silicon%20.dmg-000000?style=for-the-badge&logo=apple&logoColor=white" /></a>
  <a href="https://github.com/1905/rs-mx4-mouse/releases/latest/download/RMX4-macos-x86_64.dmg"><img alt="Download for macOS (Intel)" src="https://img.shields.io/badge/Download-macOS%20Intel%20.dmg-555555?style=for-the-badge&logo=apple&logoColor=white" /></a>
  <br />
  <a href="https://github.com/1905/rs-mx4-mouse/releases/latest/download/rs-mx4-linux-x86_64.tar.gz"><img alt="Download for Linux (x86_64)" src="https://img.shields.io/badge/Download-Linux%20x86__64%20.tar.gz-FCC624?style=for-the-badge&logo=linux&logoColor=black" /></a>
  <a href="https://github.com/1905/rs-mx4-mouse/releases/latest/download/rs-mx4-windows-x86_64.zip"><img alt="Download for Windows (x86_64)" src="https://img.shields.io/badge/Download-Windows%20x86__64%20.zip-0078D6?style=for-the-badge&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI+PHBhdGggZD0iTTAgMy40NDlMOS43NSAyLjF2OS40NTFIMG0xMC45NDktOS42MDJMMjQgMHYxMS40SDEwLjk0OU0wIDEyLjZoOS43NXY5LjQ1MUwwIDIwLjY5OU0xMC45NDkgMTIuNkgyNFYyNGwtMTIuOS0xLjgwMSIvPjwvc3ZnPg==" /></a>
  <br />
  <a href="https://github.com/1905/rs-mx4-mouse/releases/latest"><img alt="All releases and SHA256SUMS" src="https://img.shields.io/badge/All%20Releases-SHA256SUMS-2F363D?style=for-the-badge&logo=github&logoColor=white" /></a>
</p>

| Platform | File | Contents |
| --- | --- | --- |
| macOS Apple Silicon | [`RMX4-macos-arm64.dmg`](https://github.com/1905/rs-mx4-mouse/releases/latest/download/RMX4-macos-arm64.dmg) | `RMX4.app`: menu-bar GUI + CLI |
| macOS Intel | [`RMX4-macos-x86_64.dmg`](https://github.com/1905/rs-mx4-mouse/releases/latest/download/RMX4-macos-x86_64.dmg) | `RMX4.app`: menu-bar GUI + CLI |
| macOS (CLI only) | [`rs-mx4-macos-arm64.tar.gz`](https://github.com/1905/rs-mx4-mouse/releases/latest/download/rs-mx4-macos-arm64.tar.gz), [`rs-mx4-macos-x86_64.tar.gz`](https://github.com/1905/rs-mx4-mouse/releases/latest/download/rs-mx4-macos-x86_64.tar.gz) | `rs-mx4` binary |
| Linux x86_64 | [`rs-mx4-linux-x86_64.tar.gz`](https://github.com/1905/rs-mx4-mouse/releases/latest/download/rs-mx4-linux-x86_64.tar.gz) | `rs-mx4` (CLI + GPUI window), `rs-mx4-cli` (headless CLI), app icon + `.desktop` launcher (`install-linux.sh`), `70-rs-mx4.rules` udev rule |
| Windows x86_64 | [`rs-mx4-windows-x86_64.zip`](https://github.com/1905/rs-mx4-mouse/releases/latest/download/rs-mx4-windows-x86_64.zip) | `rs-mx4.exe` (with embedded app icon) |

Verify a download against [`SHA256SUMS.txt`](https://github.com/1905/rs-mx4-mouse/releases/latest/download/SHA256SUMS.txt): `shasum -a 256 -c SHA256SUMS.txt --ignore-missing` (macOS) or `sha256sum -c SHA256SUMS.txt --ignore-missing` (Linux).

### Install

**macOS**

1. Open the `.dmg` and drag `RMX4.app` to `Applications`.
2. The app is ad-hoc signed, not notarized. Clear the quarantine flag once, then open it:
   ```bash
   xattr -cr /Applications/RMX4.app
   open /Applications/RMX4.app
   ```
3. Grant **Input Monitoring** and **Accessibility** when asked (see [Safety & macOS permissions](#safety--macos-permissions)).
4. The CLI is inside the app: `/Applications/RMX4.app/Contents/MacOS/rs-mx4 --help`.

**Linux** (x86_64, glibc 2.39+, for example Ubuntu 24.04, Fedora 40, Debian 13)

```bash
tar -xzf rs-mx4-linux-x86_64.tar.gz
cd rs-mx4-linux-x86_64
# Install binaries, desktop launcher, and 512x512 app icon into ~/.local:
./install-linux.sh
# Let your desktop user open Logitech hidraw devices without root:
sudo install -m 0644 70-rs-mx4.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
# Reconnect the mouse, then launch RMX4 from your app menu or:
rs-mx4 info
rs-mx4 gui        # GPUI settings window (X11 or Wayland)
```

- `rs-mx4` (GUI + CLI) links `libudev`, `libxkbcommon`, `libxkbcommon-x11` and `libxcb` (Wayland and Vulkan are loaded at runtime). Desktop installs have them. It does not start at all without them, not even for CLI commands. `rs-mx4 gui` also needs a working Vulkan driver (Mesa, NVIDIA or AMD).
- `rs-mx4-cli` is the same CLI without the GUI. It links only `libudev`, so use it on servers and minimal installs: `./rs-mx4-cli info`, `./rs-mx4-cli run`.

**Windows** (x86_64)

1. Extract `rs-mx4-windows-x86_64.zip`.
2. Open a terminal in that folder and run `.\rs-mx4.exe info`.
3. `BUILD-VARIANT.txt` in the zip says `gui` (`.\rs-mx4.exe gui` opens the settings window) or `headless` (CLI only).

### Platform support

| Feature | macOS | Linux | Windows |
| --- | --- | --- | --- |
| CLI (`devices`, `info`, `dpi`, `haptic`, `buttons`, `bind`, `run`) | ✓ | ✓ | ✓ |
| GPUI settings window (`rs-mx4 gui`) | ✓ | ✓ | ✓ when `BUILD-VARIANT.txt` says `gui` |
| Menu-bar / tray icon | ✓ | ✗ (closing the window quits) | ✗ (closing the window quits) |
| Button → keyboard shortcut | ✓ (Accessibility) | ✗ (button keeps its native action) | ✗ (button keeps its native action) |
| Button → `open:<target>` | `open -a <app>` | `xdg-open <target>` | `start "" <target>` |
| Launch at login | ✓ (LaunchAgent) | ✗ | ✗ |

<p align="center">
  <img src="assets/rmx4-gui.png" alt="RMX4 native macOS GPUI app" width="420" />
</p>

## Workspace

- `crates/mx4-core` — Pure Rust HID++ 2.0 driver over `hidapi` (`macos-shared-device` / `IOHIDManager`), Bluetooth long-report (`0x11`) & Bolt slot probing with mouse capability validation, non-persistent button diversion (`0x1B04`), DPI (`0x2201`, 200..8000 step 50), haptic intensity & 16 waveforms (`0x19B0`), SmartShift wheel mode (`0x2111`), unified battery (`0x1004`), macOS `CGEventPost` shortcut dispatcher, atomic locked TOML config, and LaunchAgent helper.
- `crates/mx4-gui` — Native macOS Metal UI built with **GPUI** (`0.2.2`) + `NSStatusItem` menu bar icon. Closing the settings window (`Cmd+W` or red button) keeps button remapping running in the menu bar; click the tray icon or Dock icon to reopen, or press `Cmd+Q` / **Quit** to release all diverts and exit cleanly.
- `crates/mx4` — Unified `rs-mx4` binary combining CLI commands, headless `rs-mx4 run` daemon, and `rs-mx4 gui` (optional `gui` Cargo feature enabled by default; pass `--no-default-features` for a headless CLI binary without GPUI/Metal).

## Quick start

```bash
# Run tests
cargo test --workspace

# Launch native GPUI menu-bar app
cargo run -- gui

# Build headless CLI only (no GPUI/Metal)
cargo build --release --no-default-features

# Build macOS RMX4.app + DMG installer (ad-hoc for local use;
# set CODESIGN_IDENTITY and optionally NOTARY_PROFILE for Gatekeeper distribution)
./scripts/build-dmg.sh

# Cross-build the Intel DMG on Apple Silicon (what the release workflow does)
rustup target add x86_64-apple-darwin
./scripts/build-dmg.sh --target x86_64-apple-darwin --arch-label x86_64 --out-name RMX4-macos-x86_64.dmg
```

Linux build dependencies (Ubuntu/Debian):

```bash
sudo apt-get install pkg-config libudev-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev
```

`Cargo.lock` pins `libc` to `0.2.189`: `libc 0.2.190+` removed `ENOATTR` on Linux and breaks `xattr 0.2.3`, which GPUI pulls in (`gpui_http_client` → `zed-async-tar`). Build with `--locked` and do not run a blanket `cargo update` until GPUI moves off `xattr 0.2`.

Windows: the GPUI build needs `fxc.exe` from the Windows 10/11 SDK. If it is not on `PATH`, set `GPUI_FXC_PATH` to its full path.

## Releases

Pushing a `v*` tag runs [`.github/workflows/release.yml`](.github/workflows/release.yml). It builds macOS (arm64 + x86_64 DMG and tarball), Linux and Windows, writes `SHA256SUMS.txt`, and publishes a GitHub Release. The tag must match the workspace version in `Cargo.toml`. Asset names have no version, so the `/releases/latest/download/<file>` links above always point at the newest release.

## CLI

All query commands support `--json`:

```bash
rs-mx4 devices
rs-mx4 info
rs-mx4 features
rs-mx4 buttons
rs-mx4 bind back --to "cmd+["
rs-mx4 bind forward --to "cmd+]"
rs-mx4 bind gesture --to "mission-control"
rs-mx4 bind haptic --to "cmd+shift+4"
rs-mx4 dpi 1600
rs-mx4 haptic medium
rs-mx4 haptic --play sharp-collision
rs-mx4 haptic --list
rs-mx4 permissions
rs-mx4 run
rs-mx4 gui
```

## Config

Stored in:

- macOS / Linux: `$XDG_CONFIG_HOME/rs-mx4/config.toml`, default `~/.config/rs-mx4/config.toml`
- Windows: `%APPDATA%\rs-mx4\config.toml`

Override with `--config <path>`.

```toml
autostart = false
dpi = 1600
haptic_level = 50
wheel_mode = "ratchet"

[buttons]
back = "cmd+["
forward = "cmd+]"
gesture = "mission-control"
haptic = "cmd+shift+4"
smart_shift = "system"
middle = "system"
```

## Safety & macOS permissions

- Button diversion uses `REPROG_CONTROLS_V4.setCidReporting` **without** the `persist` bit (`flags = 0x03`). Quitting (`Cmd+Q`, `SIGINT`, `SIGTERM`) releases all diverts cleanly; power-cycling the mouse always restores factory defaults.
- Shortcut-bound buttons are only diverted when macOS Accessibility permission is granted, so denied permission never leaves native mouse buttons dead.
- macOS requires standard user permissions under **System Settings → Privacy & Security**:
  - **Input Monitoring** (to read HID++ 2.0 events from the mouse)
  - **Accessibility** (to post synthetic shortcuts via `CGEventPost`)
