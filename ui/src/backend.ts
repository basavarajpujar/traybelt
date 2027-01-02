// The only file that talks to the Rust side.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Level { total: number; free: number }
export interface App { name: string; ram: number; swap: number; vram: number; processes: number; estimated: boolean }
export interface LoadedModel { names: string[]; app: string; pid: number; ram: number; vram: number }
export interface MemoryReport {
  levels: { ram: Level; swap: Level; gpus: (Level & { name: string })[] };
  apps: App[];
  models: LoadedModel[];
}

export type Group = "cache" | "leftover" | "build" | "model" | "personal";
export interface Candidate {
  group: Group; name: string; path: string; bytes: number; partial: boolean; in_use: boolean;
  changed: number | null; note: string; command: string | null;
}
export interface DiskReport {
  drives: (Level & { mount: string })[];
  candidates: Candidate[];
  sees_open_files: boolean;
}

const native = "__TAURI_INTERNALS__" in window;

export interface Port {
  port: number; protocol: "TCP" | "UDP"; app: string | null; pids: number[]; addresses: string[];
  reachable: boolean; usual: string | null; command: string | null;
}
export interface PortsReport { ports: Port[]; lists_hidden: boolean }

export interface BusyApp { name: string; cpu: number; threads: number; gpu: number; seconds: number; processes: number }
export interface Part { kind: "processor" | "graphics" | "drive" | "memory"; name: string | null; celsius: number; limit: number | null; slowed: boolean }
export interface Battery {
  percent: number; state: "charging" | "discharging" | "idle"; watts: number | null; seconds: number | null;
  health: number | null; cycles: number | null;
}
export interface CpuReport {
  name: string; threads: number; busy: number; gpus: { name: string; busy: number; watts: number | null }[]; apps: BusyApp[];
  parts: Part[]; fans: { name: string; rpm: number | null; percent: number | null }[]; slowed_seconds: number | null;
  batteries: Battery[] | null;
}

export interface Server {
  kind: "dev" | "service"; name: string; project: string | null; folder: string | null; ports: number[];
  seconds: number; ram: number; swap: number; estimated: boolean; processes: number;
  service: string | null; command: string | null;
}
export interface Container {
  engine: string; name: string; image: string; project: string | null; ports: number[];
  started: string; ram: number | null; command: string;
}
export interface ContainersReport { engines: string[]; containers: Container[]; problems: { engine: string; reason: string }[] }

export interface Repo {
  name: string; path: string; worktree_of: string | null; submodule_of: string | null; branch: string | null;
  changed: number; unpushed: number; branches: string[]; stashes: number; has_remote: boolean;
  committed: number | null; problem: string | null; command: string;
}
export interface GitReport { installed: boolean; repos: Repo[] }

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  // `npm run dev` in a normal browser shows made-up data, for working on the interface.
  if (import.meta.env.DEV && !native) {
    const { sample } = await import("./sample");
    return sample(command) as T;
  }
  return invoke<T>(command, args);
}

/** The tray menu asks for a utility while the window is open. */
export function onOpenTool(open: (id: string) => void) {
  if (native) listen<string>("open-tool", (event) => open(event.payload));
}

export const memory = () => call<MemoryReport>("memory");
export const cpu = () => call<CpuReport>("cpu");
export const disk = () => call<DiskReport>("disk");
export const ports = () => call<PortsReport>("ports");
export const servers = () => call<Server[]>("servers");
export const containers = () => call<ContainersReport>("containers");
export const git = () => call<GitReport>("git");
export const copyText = (text: string) => call<void>("copy_text", { text });
export const showInFolder = (path: string) => call<void>("show_in_folder", { path });
