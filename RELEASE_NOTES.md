New: a **Dev servers** page that shows what you've left running.

- See the servers in your projects, your databases, and your Docker or Podman containers in one list.
- Each one shows its ports, how long it's been up and how much memory it's using.
- Copy the command that stops it. Servers run by systemd get a `systemctl` command, because systemd may restart them if they're only killed. Traybelt never stops anything itself.

Programs that don't open a port, such as background workers, aren't listed.

To update, install the new package the same way as before, then quit Traybelt from its tray menu and open it again.

**What Traybelt does**

- See how much RAM, VRAM, swap and disk space is left from your system tray.
- See which apps and AI models are using memory.
- See which app is using each network port, and whether other devices could connect.
- See which dev servers, databases and containers are running.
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
