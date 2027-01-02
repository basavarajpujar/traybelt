// Fictional data for working on the interface in a browser, and for the website's screenshots.
// Round numbers and example names only: never paste in readings from a real computer.
// Not part of release builds.
import type { CpuReport, BusyApp, DiskReport, MemoryReport, Port, PortsReport, Server, ContainersReport, GitReport, Repo } from "./backend";

const G = 2 ** 30;
const app = (name: string, ram: number, vram = 0, swap = 0, processes = 1, estimated = false) =>
  ({ name, ram: ram * G, vram: vram * G, swap: swap * G, processes, estimated });

const memory: MemoryReport = {
  levels: {
    ram: { total: 32 * G, free: 9 * G },
    swap: { total: 4 * G, free: 3 * G },
    gpus: [{ name: "Example GPU", total: 16 * G, free: 6 * G }],
  },
  apps: [
    app("browser", 5, 0.5, 0.25, 12), app("model-server", 4, 8), app("node dev-server (example-shop)", 3),
    app("code-editor", 2.5, 0.25, 0, 8), app("database", 2, 0, 0.5, 4, true), app("build-tool (example-app)", 1.5, 0, 0.25),
    app("python3 train.py (example-project-with-a-long-name)", 1.25), app("chat-app", 1, 0.25, 0, 3),
    app("desktop-shell", 0.75, 0.5), app("container-service", 0.5, 0, 0, 1, true),
    ...Array.from({ length: 10 }, (_, i) => app(`example-helper-${i + 1}`, 0.125)),
  ],
  models: [{ names: ["example-model:7b"], app: "model-server", pid: 12345, ram: 4 * G, vram: 8 * G }],
};

const busy = (name: string, cpu: number, gpu = 0, hours = 1, processes = 1): BusyApp =>
  ({ name, cpu, gpu, threads: (cpu / 100) * 16, seconds: hours * 3600, processes });
const cpu: CpuReport = {
  name: "Example processor", threads: 16, busy: 60,
  gpus: [{ name: "Example GPU", busy: 40, watts: 50 }],
  apps: [
    busy("build-tool (example-app)", 25, 0, 2, 8), busy("browser", 10, 10, 5, 12), busy("python3 train.py (example-project)", 6.25, 25, 20),
    busy("node dev-server (example-shop)", 6, 0, 70), busy("code-editor", 4, 2, 3, 8), busy("desktop-shell", 2, 3, 1), busy("chat-app", 1, 0, 0.5, 3),
  ],
  parts: [
    { kind: "processor", name: null, celsius: 92, limit: 100, slowed: false },
    { kind: "graphics", name: "Example GPU", celsius: 65, limit: 95, slowed: false },
    { kind: "drive", name: "Example SSD", celsius: 45, limit: 85, slowed: false },
  ],
  fans: [{ name: "cpu fan", rpm: 4000, percent: null }, { name: "Example GPU", rpm: null, percent: 50 }],
  slowed_seconds: 0,
  batteries: [{ percent: 60, state: "discharging", watts: 30, seconds: 4500, health: 85, cycles: 250 }],
};

const item = (group: DiskReport["candidates"][number]["group"], name: string, gb: number, note = "", command: string | null = null, in_use = false) =>
  ({ group, name, path: name, bytes: gb * G, partial: name.startsWith("apt"), in_use, changed: group === "model" ? 1780000000 : null, note, command });

const disk: DiskReport = {
  drives: [{ mount: "/", total: 500 * G, free: 40 * G }, { mount: "/media/example-backup", total: 1000 * G, free: 750 * G }],
  sees_open_files: true,
  candidates: [
    item("model", "example-model:7b", 8, "Ollama", "ollama rm example-model:7b", true),
    item("model", "example-org/image-model", 6, "Hugging Face", "rm -r ~/.cache/huggingface/hub/models--example-org--image-model"),
    item("cache", "~/.cache/pip", 7, "", "pip cache purge"),
    item("cache", "~/.cache/example-browser", 2, "Clear it from the browser's settings", null, true),
    item("cache", "apt package downloads", 1, "", "sudo apt clean"),
    item("leftover", "System journal", 2, "If trimmed to 500 MB", "sudo journalctl --vacuum-size=500M"),
    item("leftover", "Trash", 1, "", "gio trash --empty"),
    item("build", "~/code/example-shop/node_modules", 2, "Reinstall with npm, yarn or pnpm", "rm -r ~/code/example-shop/node_modules", true),
    item("build", "~/code/example-blog/.next", 1, "Recreated by the next build or dev run", "rm -r ~/code/example-blog/.next"),
    item("personal", "~/Downloads/example-video.mp4", 3),
  ],
};

const port = (port: number, app: string | null, reachable: boolean, protocol: Port["protocol"] = "TCP", usual: string | null = null): Port => ({
  port, protocol, app, reachable, usual, pids: app ? [10000 + port] : [], command: app ? `kill ${10000 + port}` : null,
  addresses: [reachable ? "0.0.0.0" : "127.0.0.1"],
});
const ports: PortsReport = {
  lists_hidden: true,
  ports: [
    port(22, null, true, "TCP", "SSH"), port(631, null, false, "TCP", "printing"),
    port(3000, "node dev-server (example-shop)", true), port(3001, "node dev-server (example-blog)", false),
    port(5353, "browser", true, "UDP"), port(5432, "database", false), port(8000, "python3 manage.py (example-api)", false),
    port(8080, "model-server", true),
  ],
};

const HOUR = 3600;
const MB = 2 ** 20;
const GB = 2 ** 30;
const server = (name: string, project: string | null, port: number, hours: number, ram: number, service: string | null = null): Server => ({
  kind: project ? "dev" : "service", name, project, folder: project ? `/home/you/${project}` : null, ports: [port], seconds: hours * HOUR,
  ram, swap: 0, estimated: false, processes: 1, service, command: service ? `systemctl --user stop ${service}` : `kill ${10000 + port}`,
});
const servers: Server[] = [
  server("node dev-server", "example-shop", 3000, 72, 3 * GB), server("node dev-server", "example-blog", 3001, 5, 1 * GB),
  server("python3 manage.py", "example-api", 8000, 2, 256 * MB), server("PostgreSQL", null, 5432, 96, 512 * MB, "example-db.service"),
];
const containers: ContainersReport = {
  engines: ["docker"], problems: [],
  containers: [
    { engine: "docker", name: "example-search", image: "search:1", project: "example-shop", ports: [9200], started: new Date(Date.now() - 48 * HOUR * 1000).toISOString(), ram: 1 * GB, command: "docker stop example-search" },
    { engine: "docker", name: "example-cache", image: "cache:1", project: "example-shop", ports: [6379], started: new Date(Date.now() - 48 * HOUR * 1000).toISOString(), ram: 64 * MB, command: "docker stop example-cache" },
  ],
};

const repo = (name: string, daysAgo: number, work: Partial<Repo> = {}): Repo => ({
  name, path: `/home/you/code/${name}`, worktree_of: null, submodule_of: null, branch: "main", changed: 0, unpushed: 0, branches: [],
  stashes: 0, has_remote: true, committed: Date.now() / 1000 - daysAgo * 24 * HOUR, problem: null, command: `git -C /home/you/code/${name} status`, ...work,
});
const git: GitReport = {
  installed: true,
  repos: [
    repo("example-shop", 0, { branch: "checkout-page", changed: 4, unpushed: 2, branches: ["checkout-page"] }),
    repo("example-blog", 3, { unpushed: 5, branches: ["new-theme", "search"] }),
    repo("example-api", 12, { stashes: 1 }),
    repo("example-notes", 90, { unpushed: 20, branches: ["main"], has_remote: false }),
    repo("example-site", 30), repo("example-tools", 200),
  ],
};

export async function sample(command: string): Promise<unknown> {
  if (command === "disk") await new Promise((r) => setTimeout(r, 700));
  return command === "memory" ? memory : command === "cpu" ? cpu : command === "disk" ? disk : command === "ports" ? ports : command === "servers" ? servers : command === "containers" ? containers : command === "git" ? git : undefined;
}
