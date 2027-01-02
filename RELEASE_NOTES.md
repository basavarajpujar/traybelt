New: a **Git projects** page that shows which projects have work that's only on this computer.

- See uncommitted changes, unpushed commits on any branch, and stashes, including in worktrees and submodules.
- Copy a command that shows the details, or open the folder.
- Traybelt only reads your projects and never contacts a Git server, so "unpushed" is as of your last fetch or push. Files that Git ignores aren't counted.

Fixed: on the Network ports page, the command to stop a server run by systemd is now a `systemctl` command, because systemd may restart a server that's only killed.

To update, install the new package the same way as before, then quit Traybelt from its tray menu and open it again.

**What Traybelt does**

- See how much RAM, VRAM, swap and disk space is left from your system tray.
- See which apps and AI models are using memory.
- See which app is using each network port, and whether other devices could connect.
- See which dev servers, databases and containers are running.
- See which Git projects have work that isn't pushed.
- Find what you could clear, and copy the command to do it. Traybelt never deletes anything itself.

**Which file do I need?** For Linux on 64-bit Intel and AMD computers.

| System | File |
|---|---|
| Ubuntu 22.04+, Debian 12+, Linux Mint 21+ | `traybelt-linux-amd64.deb` |
| Fedora | `traybelt-linux-x86_64.rpm` |
| Other Linux | `traybelt-linux-x86_64.AppImage` |

[How to install](https://github.com/basavarajpujar/traybelt#install)

**Good to know**

- VRAM needs an NVIDIA graphics card.
- GNOME outside Ubuntu needs the AppIndicator extension to show tray icons.
- Updates don't install themselves.
