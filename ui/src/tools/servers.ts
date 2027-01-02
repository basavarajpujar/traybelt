import { containers, copyText, servers, type Container, type ContainersReport, type Server } from "../backend";
import { act, el, human, sum } from "../dom";
import type { Tool } from "../tool";

const REFRESH = 5000;
/** Asking Docker for memory use is slow, so it's done less often. */
const CONTAINERS_REFRESH = 15000;

function uptime(seconds: number): string {
  const units: [number, string][] = [[86400, "day"], [3600, "hour"], [60, "minute"]];
  for (const [size, name] of units) {
    const n = Math.floor(seconds / size);
    if (n) return `up ${n} ${name}${n > 1 ? "s" : ""}`;
  }
  return "just started";
}

const portText = (ports: number[]) => (ports.length ? `port${ports.length > 1 ? "s" : ""} ${ports.join(", ")}` : "");
const engineName = (engine: string) => (engine === "docker" ? "Docker" : "Podman");

function row(name: string, details: string[], ram: string, title: string, command: string | null): HTMLElement {
  return el("li", {},
    el("div", { class: "what", title },
      el("strong", {}, name),
      el("span", { class: "quiet" }, details.filter(Boolean).join(" · "))),
    el("span", { class: "size" }, ram),
    el("div", { class: "actions stop" }, command ? el("button", {
      "aria-label": `Copy command to stop ${name}`,
      title: command,
      click: () => act(copyText(command), `Copied. Paste it in a terminal to stop ${name}.`, "Couldn't copy"),
    }, "Copy stop command") : null));
}

function serverRow(s: Server): HTMLElement {
  const ram = `${s.estimated ? "~" : ""}${human(s.ram)}`;
  // Swap matters here: a server left idle for days may be mostly in swap.
  const swap = s.swap >= 2 ** 26 ? `${human(s.swap)} more in swap` : "";
  const ports = portText(s.ports) || "ports hidden";
  return row(s.project ?? s.name, [s.project ? s.name : "", ports, uptime(s.seconds), swap], ram,
    [s.folder, s.service && `Run by ${s.service}`].filter(Boolean).join("\n"), s.command);
}

function containerRow(c: Container, several: boolean): HTMLElement {
  const started = Date.parse(c.started.replace(/\.\d+/, ""));
  const up = Number.isNaN(started) ? "" : uptime((Date.now() - started) / 1000);
  return row(c.name, [c.image, c.project ? `part of ${c.project}` : "", portText(c.ports), up, several ? engineName(c.engine) : ""],
    c.ram === null ? "" : human(c.ram), "", c.command);
}

const tool: Tool = {
  id: "servers",
  title: "Dev servers",
  order: 40,
  open(page) {
    const status = el("p", { class: "quiet", role: "status" }, "Looking for running servers…");
    page.append(status);
    const list = (name: string) => {
      const rows = el("ul", { class: "rows servers" });
      const section = el("section", {}, el("h2", {}, name), rows);
      section.hidden = true;
      page.append(section);
      let drawn = "";
      return (items: unknown, draw: () => HTMLElement[]) => {
        // Leave the rows alone when nothing changed, so a focused button stays focused.
        const now = JSON.stringify(items);
        if (now === drawn) return;
        drawn = now;
        rows.replaceChildren(...draw());
        section.hidden = false;
      };
    };
    const dev = list("In your projects");
    const services = list("Databases and services");
    const boxes = list("Containers");

    let stopped = false;
    const timers: number[] = [];
    /** Runs now, then again a while after each answer, but not while the window is hidden. */
    function repeat(every: number, slot: number, read: () => Promise<void>) {
      let first = true;
      const turn = async () => {
        if (first || !document.hidden) await read();
        first = false;
        if (!stopped) timers[slot] = window.setTimeout(turn, every);
      };
      turn();
    }

    const none = (text: string) => () => [el("li", { class: "quiet" }, text)];
    function draw(all: Server[]) {
      const ram = sum(all.map((s) => s.ram));
      status.textContent = all.length ? `${all.length} running, using ${human(ram)} of RAM` : "";
      // Seconds change every time; only redraw when the words do.
      const words = (s: Server) => ({ ...s, seconds: uptime(s.seconds), ram: human(s.ram), swap: human(s.swap) });
      const mine = all.filter((s) => s.kind === "dev");
      const others = all.filter((s) => s.kind === "service");
      dev(mine.map(words), mine.length ? () => mine.map(serverRow) : none("No dev servers are running."));
      services(others.map(words), others.length ? () => others.map(serverRow) : none("None are running."));
    }

    function drawContainers(r: ContainersReport) {
      const several = r.engines.length > 1;
      const problems = r.problems.map((p) => `Couldn't read ${engineName(p.engine)}: ${p.reason}.`);
      const empty = r.engines.length ? "No containers are running." : "Docker and Podman aren't installed.";
      const minute = r.containers.length ? Math.floor(Date.now() / 60000) : 0;
      boxes([r, minute], () => [
        ...r.containers.map((c) => containerRow(c, several)),
        ...(problems.length ? problems : r.containers.length ? [] : [empty]).map((t) => el("li", { class: "quiet" }, t)),
      ]);
    }

    repeat(REFRESH, 0, async () => {
      try {
        const next = await servers();
        if (!stopped) draw(next);
      } catch (error) {
        if (!stopped) status.textContent = `Couldn't read running servers: ${error}`;
      }
    });
    repeat(CONTAINERS_REFRESH, 1, async () => {
      try {
        const next = await containers();
        if (!stopped) drawContainers(next);
      } catch (error) {
        if (!stopped) boxes(String(error), none(`Couldn't read containers: ${error}`));
      }
    });
    return () => { stopped = true; timers.forEach(clearTimeout); };
  },
};
export default tool;
