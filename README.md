# Traybelt

A tool belt for developers that lives in your system tray. Free and open source.

**Status:** in development. Linux comes first; macOS and Windows are planned and have not been tested yet.

![Traybelt's Memory page, with example data](website/images/memory-light.png)

## Utilities

- **Memory:** how much RAM, VRAM and swap is left, and which apps and AI models are using it. VRAM needs an NVIDIA graphics card.
- **Disk cleanup:** how much space is left, what you could clear, and how much each item would really free.

Traybelt only looks. It never deletes anything: you copy a command and run it yourself. It sends nothing over the network.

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

`npm run tauri build -- --bundles deb` makes only the Debian package. The `.deb` has been built on Ubuntu 24.04. The AppImage has not been built successfully yet: packaging hit a time limit on the first attempts, so treat it as untested.

`npm run dev` on its own serves the interface at http://localhost:1420 with made-up data, for working on it in a browser.

On GNOME, tray icons need the AppIndicator extension. Ubuntu includes it.

## Add a utility

1. Put the measuring code in `crates/core/src`. Anything specific to one operating system goes in `platform.rs`.
2. Add a command in `src-tauri/src/commands.rs`, list it in `main.rs`, and add its types to `ui/src/backend.ts`.
3. Add a page in `ui/src/tools`. It appears in the sidebar by itself. `ui/src/tool.ts` describes what it must provide.
4. To put it in the tray menu, add it to `TOOLS` in `src-tauri/src/tray.rs`.

## Command line version

`scripts/whatsleft` is the Python script Traybelt grew out of. It shows the same information in a terminal on Linux, and also only looks. It needs Python 3.8 or newer: run `scripts/whatsleft --help`.

## Website

`website/` is a plain static site. Open `website/index.html` to view it.

## License

[MIT](LICENSE)
