<p align="center">
  <img src="assets/deskora-logo.png" alt="Deskora" width="440">
</p>

# Deskora

[![Leggi in italiano](https://img.shields.io/badge/Leggi_in-italiano-2f6fed?style=for-the-badge)](README.it.md)

A native VNC viewer for **Windows**, written in **Rust**. A modern, essential interface, direct connections without an account and more room for the remote desktop. Adjustable wheel and a Mac preset to make up for slow scrolling.

Deskora implements the RFB/VNC protocol and works without any other viewer installed. The remote computer must be running a compatible VNC server that your network or VPN can reach.

> The interface is currently in Italian. This guide gives the labels as they appear on screen, with their meaning in brackets.

## Why Deskora

- **Clean installation or portable version.** A per-user installer that needs no administrator rights, with an optional desktop icon; or a single portable `.exe`. No other VNC client or Python/Node runtime to install.
- **Direct connections, no account.** Use the VNC server you already have on your network or VPN, without sign-ups or Deskora cloud services.
- **Essential interface.** Address, password and **Connetti** (Connect). Settings are gathered in **Opzioni** (Options), and buttons are clearly visible.
- **More room for the remote desktop.** Full screen with an auto-hiding bar and three view modes, remembered for the next time: **Riempi** (Fill), **Adatta** (Fit) and **100%**.
- **A wheel you can adjust.** Change its speed during the session, or use the **Preset Mac** made to compensate for scrolling that is too slow with macOS Screen Sharing.
- **Quality that suits your connection.** **Nitida** (Sharp) loses no detail, **Bilanciata** (Balanced) reduces the data with almost invisible differences, **Fluida** (Smooth) reduces it to the minimum for slow networks. The encodings actually used depend on the server.
- **A faithful picture at any size.** The remote screen is resized by the graphics card without blur and without losing thin lines; when the sizes match, the copy is exact.
- **Recent computers one click away.** The last five connections are listed with address and port. One click connects at once if the password is saved, otherwise it opens the panel to enter it.
- **Passwords remembered only if you want, and encrypted.** Turn on **Ricorda password** (Remember password) to save it after a successful login. Windows encrypts it (DPAPI) for your account: it never appears in clear text in the preferences file. From then on you connect without typing it again. To forget it, press the padlock next to the computer.
- **Useful controls in the session.** Mouse, dragging, Unicode keyboard, vertical and horizontal scrolling, text clipboard, view only, manual refresh and Ctrl+Alt+Del.
- **Updates handled in the background.** The screen is decoded on a separate thread; waiting updates are merged to limit redundant work.
- **Reverse connections too.** Listening mode receives a connection started by a compatible VNC server.

Deskora is for people who already have a reachable VNC server and want an essential Windows client to access their own computers over a LAN or VPN.

## Adjustable wheel and Mac preset

If you have to turn the wheel a lot to move a little with macOS Screen Sharing, you can adjust scrolling directly in Deskora:

1. During the session, open **Opzioni** (Options).
2. Press **Preset Mac** to set the speed to **20×**.
3. Move the slider or edit the number, from **0.5× to 32×**, until you find the right value.

The adjustment works in the viewer: you can make up for slow scrolling without changing the settings of the Mac. The result depends on the server and on the remote application; the preset does not guarantee the same behaviour in every macOS app.

## Quick start

1. Install with **Deskora-Installer.exe** (or use the portable **Deskora.exe**) and start Deskora.
2. Enter the name or IP address of the remote computer and press **Continua** (Continue), or choose a computer from **Recenti** (Recent).
3. In the panel that opens, enter the VNC password if required and press **Connetti** (Connect).

The initial port is **5900**, which you can change in **Opzioni** (Options). You can also use `computer::6000` for a specific port, or `computer:2` for display 2, relative to the configured base port.

The first connection opens in full screen. The next ones open the way you left the last session: full screen, maximized or in a window, with the same size. **Ctrl+Alt+Shift+F** turns full screen on or off. The session bar holds the view and the options; in full screen it hides after a few seconds and comes back when you rest the mouse on the mark in the middle of the top edge.

With a shared clipboard, text copied during the session is sent when you return to the remote screen; text copied before is sent only if you press Ctrl+V. Content that password managers mark as confidential is sent only with Ctrl+V.

Recent addresses appear after a successful connection. Preferences and history are in `%APPDATA%\Deskora\preferences.json`, so the program folder and the desktop stay clean. For portable mode, create a `preferences.json` (even an empty one) next to `Deskora.exe`: if it is there, Deskora uses it. Saved passwords only work for the Windows account and PC they were saved on: if you move the folder elsewhere you have to enter them again. Encryption does not protect against programs that run under your own account. If the file is damaged, Deskora recovers the values it can read and keeps the original in `preferences.damaged.json`. The details of a fatal error are in `crash.log`, in the same folder.

**Opzioni → Connessione in ascolto** (Options → Listening connection) receives sessions started by the remote server; the initial port is **5500**. Whoever connects is not identified, so Deskora never sends them a password: the server must not require one for outgoing connections.

## Compatibility and limits

- RFB 3.3, 3.7 and 3.8; access without authentication, classic VNC password and Tight negotiation.
- Raw, CopyRect, RRE, Hextile, zlib, Tight and ZRLE encodings; remote cursor and resolution changes. Continuous updates with the servers that offer them (such as TigerVNC).
- Unicode keyboard and classic RFB Latin-1 text clipboard. In the clipboard, characters outside Latin-1 become `?`.
- **Classic VNC does not encrypt traffic:** use a trusted network or a VPN.
- No file transfer, audio, cloud relay or RDP/H.264 support. Smoothness also depends on the server and the network; 60 fps are not guaranteed.
- The Mac preset adjusts scrolling; check the result in each macOS application with your own server.

## Building

You need Rust with support for the 2024 edition, the MSVC toolchain and the Windows SDK (Visual Studio Build Tools, C++ workload).

```powershell
cargo build --locked --release
```

The compiled program is `target/release/deskora.exe`. Logo and icons are embedded in the executable.

To create the installer and the portable package, including the notices of the dependencies:

```powershell
./scripts/package-windows.ps1
```

The result is `dist/Deskora-Installer.exe` (it needs [Inno Setup 6](https://jrsoftware.org/isinfo.php); without it, this step is skipped with a warning) and `dist/Deskora-Windows.zip`. The installer script is `installer/deskora.iss`: it installs for the current user in `%LOCALAPPDATA%\Programs\Deskora`, creates the Start menu shortcut and, if you tick the box, the one on the desktop. Local builds, packages, preferences and screenshots are excluded from the repository. `Cargo.lock` and the necessary assets are included.

### Antivirus warnings while building

Every Rust build creates new, unsigned executables: `deskora.exe`, the tests and the `build_script_build.exe` files of the dependencies. Some antivirus programs scan them one by one or flag them for their behaviour alone (for example Norton's **IDP.Generic**). To reduce the warnings:

- while developing, use `cargo check`, which does not create `deskora.exe`;
- avoid `cargo clean` unless you need it: it forces all the executables of the dependencies to be created again;
- the tools in `examples/` are compiled only with `--features dev-tools`.

For people who download the program, the lasting solution is to sign `Deskora.exe` and the installer with a code signing certificate.

## Automatic releases on GitHub

The [Windows Release](.github/workflows/release.yml) workflow starts when a `v*` tag is published. It builds on Windows x64, checks formatting, tests and Clippy, then creates the release with **Deskora-Installer.exe**, **Deskora-Windows.zip**, their SHA-256 checksums and the notes generated by GitHub.

The [Checks](.github/workflows/ci.yml) workflow checks formatting, tests and Clippy on every push to `master` and on every pull request.

To publish a release:

1. update the version in `Cargo.toml` and run `cargo check` to update `Cargo.lock`;
2. commit and push;
3. publish the tag with the same version, for example for `0.3.0`:

```powershell
git tag v0.3.0
git push origin v0.3.0
```

The tag must match the version in `Cargo.toml`. Tags with a suffix, such as `v0.2.0-rc.1`, are published as pre-releases.

A normal push of the code does not create a release. The outcome of the build is in **Actions → Windows Release**; when it succeeds, the package appears in **Releases**. Downloads are as visible as the repository: in a private repository only authorized users can download them.

## Checking

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo build --locked
./scripts/connection-check.ps1
./scripts/connection-check.ps1 -Compact
```

`connection-check.ps1` opens the real viewer, uses a simulated local RFB server and saves a screenshot in `shots/`. It does not need a remote computer.

To create screenshots without loading your personal history:

```powershell
./target/debug/deskora.exe --screenshot shots/home.png
./target/debug/deskora.exe --screenshot-size 420 460 --screenshot shots/compact.png
./target/debug/deskora.exe --show-options --screenshot shots/options.png
./target/debug/deskora.exe --show-help --screenshot shots/help.png
./target/debug/deskora.exe --sample-recents --show-password --screenshot shots/password.png
```

## Structure

- `src/main.rs`: startup and window; `src/args.rs`: command line.
- `src/app/`: application state, one file per responsibility (`connection`, `home`, `desktop`, `scaler`, `session_options`, `remote_input`, `window`, `storage`, `dialogs`, `screenshot`).
- `src/rfb/`: VNC protocol (`address`, `handshake`, `messages`, `decoder`, `jpeg`, `screen`, `session`, `wire`).
- `src/preferences.rs` and `src/session_window.rs`: preferences and window size.
- `src/theme.rs` and `src/widgets.rs`: colours, fonts, animated controls and icons.
- `src/input.rs`: keyboard and wheel translation.
- `src/platform.rs`: password encryption and Windows services.
- `build.rs`: icon, version and manifest of the executable, with `rc.exe` from the Windows SDK.
- `assets/`: logo, icon and Windows resources.
- `installer/deskora.iss`: Windows installer (Inno Setup).
- `scripts/connection-check.ps1`: check with a simulated VNC server.
- `examples/remote_profile.rs`: optional profiling (`cargo run --release --features dev-tools --example remote_profile`).
- `examples/decode_benchmark.rs`: receiving speed with a simulated local server (`cargo run --release --features dev-tools --example decode_benchmark`).
- `THIRD_PARTY_NOTICES.md` and `licenses/`: notices and licence texts of the dependencies.
