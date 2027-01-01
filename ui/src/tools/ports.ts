import { copyText, ports, type Port, type PortsReport } from "../backend";
import { act, el } from "../dom";
import type { Tool } from "../tool";

const REFRESH = 5000;

function row(p: Port): HTMLElement {
  const name = p.app ?? "Hidden app";
  const about = p.app ? `Process ${p.pids.join(", ")}` : p.usual ? `This port is usually ${p.usual}` : "Run by the system or another user";
  return el("tr", {},
    el("th", { scope: "row", class: "port" }, String(p.port), p.protocol === "UDP" ? el("span", { class: "quiet" }, " UDP") : null),
    el("td", {}, el("div", { class: "what" }, el("strong", {}, name), el("span", { class: "quiet" }, about))),
    el("td", { class: "reach", title: p.addresses.join(", ") },
      p.reachable ? el("span", { class: "tag" }, "Open to network") : el("span", { class: "quiet" }, "This computer only")),
    el("td", { class: "stop" }, p.command ? el("button", {
      "aria-label": `Copy command to stop ${name} on port ${p.port}`,
      title: p.command,
      click: () => act(copyText(p.command!), `Copied “${p.command}”. Paste it in a terminal to stop ${name}.`, "Couldn't copy"),
    }, "Copy stop command") : null));
}

/** Digits look for port numbers that start that way; anything else looks in the app's name. */
function matches(p: Port, query: string): boolean {
  if (!query) return true;
  if (/^\d+$/.test(query)) return String(p.port).startsWith(query);
  return `${p.app ?? "hidden app"} ${p.usual ?? ""} ${p.protocol}`.toLowerCase().includes(query);
}

const tool: Tool = {
  id: "ports",
  title: "Network ports",
  order: 30,
  open(page) {
    const status = el("p", { class: "quiet", role: "status" }, "Looking for open ports…");
    const search = el("input", { type: "search", placeholder: "Find a port or app", "aria-label": "Find a port or app", input: () => draw() });
    const body = el("tbody");
    const table = el("table", { class: "ports" },
      el("thead", {}, el("tr", {}, el("th", { scope: "col", class: "port" }, "Port"), el("th", { scope: "col" }, "App"),
        el("th", { scope: "col", class: "reach" }, "Who can connect"), el("th", { scope: "col", class: "stop" }, ""))), body);
    const note = el("p", { class: "quiet" });
    table.hidden = true;
    page.append(el("div", { class: "toolbar" }, search, status), table, note);

    let report: PortsReport | null = null;
    let drawn = "";
    let stopped = false;
    let timer = 0;

    function draw() {
      if (!report) return;
      const query = search.value.trim().toLowerCase();
      const shown = report.ports.filter((p) => matches(p, query));
      // Leave the rows alone when nothing changed, so a focused button stays focused.
      const now = JSON.stringify(shown);
      if (now !== drawn) {
        drawn = now;
        body.replaceChildren(...shown.map(row));
      }
      table.hidden = !shown.length;
      status.textContent = query ? `${shown.length} of ${report.ports.length} ports` : `${report.ports.length} ports in use`;
      note.textContent = !shown.length && /^\d+$/.test(query)
        ? report.lists_hidden ? `Nothing is using port ${query}.` : `None of your apps is using port ${query}. Other users' apps aren't listed.`
        : "“Open to network” means other devices could connect, unless a firewall stops them.";
    }

    async function refresh() {
      if (!report || !document.hidden) {
        try {
          const next = await ports();
          if (stopped) return;
          report = next;
          draw();
        } catch (error) {
          if (stopped) return;
          status.textContent = `Couldn't read ports: ${error}`;
        }
      }
      timer = window.setTimeout(refresh, REFRESH);
    }
    refresh();
    return () => { stopped = true; clearTimeout(timer); };
  },
};
export default tool;
