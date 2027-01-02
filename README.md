# Traybelt

A tool belt for developers that lives in your system tray. Free and open source.

**[Download for Linux](https://github.com/basavarajpujar/traybelt/releases/latest)**. macOS and Windows are planned.

![Traybelt's Memory page, with example data](website/images/memory-light.png)

## Utilities

- **Memory:** how much RAM, VRAM and swap is left, and which apps and AI models are using it. VRAM needs an NVIDIA graphics card.
- **CPU, heat & battery:** which apps keep the processor and graphics card busy, how close each part is to its heat limit, whether heat is slowing the computer down, and how long the battery will last. Graphics card use needs an NVIDIA card.
- **Network ports:** which app is using each port, which project it belongs to, and whether other devices could connect.
- **Dev servers:** the servers, databases and Docker or Podman containers you left running, with their memory, ports, project and how long they've been up.
- **Git projects:** which of your projects have uncommitted changes, unpushed commits or stashes, so that work exists only on this computer.
- **Disk cleanup:** how much space is left, what you could clear, and how much each item would really free.

Traybelt only looks. It never deletes or stops anything: you copy a command and run it yourself. What it finds stays on your computer.

About once a day, Traybelt asks GitHub for the latest version number, and adds "Get Traybelt" to its tray menu if there's a newer one. It sends nothing about you or your computer, though GitHub sees your internet address, as with any website. It never downloads or installs anything. To turn this off, untick "Check for updates" in the tray menu.

## Install

For Linux on 64-bit Intel and AMD computers.

**Ubuntu 22.04+, Debian 12+, Linux Mint 21+**

```
wget https://github.com/basavarajpujar/traybelt/releases/latest/download/traybelt-linux-amd64.deb
sudo apt install ./traybelt-linux-amd64.deb
```

**Fedora**

```
sudo dnf install https://github.com/basavarajpujar/traybelt/releases/latest/download/traybelt-linux-x86_64.rpm
```

**Other Linux**, without installing

```
wget https://github.com/basavarajpujar/traybelt/releases/latest/download/traybelt-linux-x86_64.AppImage
chmod +x traybelt-linux-x86_64.AppImage
./traybelt-linux-x86_64.AppImage
```

The AppImage uses your desktop's own graphics libraries. If it reports that `libGLESv2.so.2` is missing on a very small system, install it: the package is `libgles2` on Debian and Ubuntu.

Once installed, open **Traybelt** from your applications menu. To keep it in the tray, choose **Start at login** from its tray menu. GNOME outside Ubuntu needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) to show tray icons.

To update, install the newer package the same way. To remove it: `sudo apt remove traybelt` or `sudo dnf remove traybelt`.

## Build it

You need [Rust](https://rustup.rs), Node.js 22 or newer, and [Tauri's system packages](https://tauri.app/start/prerequisites/). On Ubuntu or Debian:

```
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev libxdo-dev build-essential
```

Then:

```
npm install
npm run tauri dev      # run it
npm run tauri build    # make installers in target/release/bundle
cargo test             # test the measurements
```

`npm run dev` on its own serves the interface at http://localhost:1420 with made-up data, for working on it in a browser.

## Add a utility

1. Put the measuring code in `crates/core/src`. Anything specific to one operating system goes in `platform.rs`.
2. Add a command in `src-tauri/src/commands.rs`, list it in `window.rs`, and add its types to `ui/src/backend.ts`.
3. Add a page in `ui/src/tools`. It appears in the sidebar by itself. `ui/src/tool.ts` describes what it must provide.
4. To put it in the tray menu, add it to `TOOLS` in `src-tauri/src/tray.rs`.

## Command line version

`scripts/whatsleft` is the Python script Traybelt grew out of. It shows the same information in a terminal on Linux, and also only looks. It needs Python 3.8 or newer: run `scripts/whatsleft --help`.

## Release

1. Set the new version in `Cargo.toml`, `package.json` and `src-tauri/tauri.conf.json`, and describe it in `RELEASE_NOTES.md`.
2. Push a tag such as `v0.1.0`. GitHub builds the packages, tries them on several distributions and prepares a draft release.
3. Check the draft on GitHub, then publish it.

## Website

https://basavarajpujar.github.io/traybelt/ is the plain static site in `website/`. Open `website/index.html` to view it locally. Changes on `main` are published automatically.

## License

[MIT](LICENSE)
