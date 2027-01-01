import { memory, type App, type LoadedModel, type MemoryReport } from "../backend";
import { el, gauge, human, type Segment } from "../dom";
import type { Tool } from "../tool";

type Key = "ram" | "swap" | "vram";
const REFRESH = 5000;
const SHORT = 12;
const COLUMNS: [Key, string][] = [["ram", "RAM"], ["swap", "Swap"], ["vram", "VRAM"]];

const top = (apps: App[], key: Key) => [...apps].sort((a, b) => b[key] - a[key]).filter((a) => a[key] > 0);
const segments = (apps: App[], key: Key): Segment[] =>
  top(apps, key).slice(0, 5).map((a, i) => ({ label: a.name, bytes: a[key], shade: i }));

function modelRow(m: LoadedModel): HTMLElement {
  return el("li", {},
    el("div", { class: "what" },
      el("strong", {}, m.names.join(", ") || "Unidentified model or GPU job"),
      el("span", { class: "quiet" }, `Run by ${m.app}, process ${m.pid}`)),
    el("span", { class: "size" }, `${human(m.vram)} VRAM`),
    el("span", { class: "size" }, `${human(m.ram)} RAM`));
}

const tool: Tool = {
  id: "memory",
  title: "Memory",
  order: 10,
  open(page) {
    const gauges = el("div", { class: "gauges" });
    const models = el("ul", { class: "rows" });
    const body = el("tbody");
    const more = el("button", { class: "link", click: () => { all = !all; draw(); } });
    const footnote = el("p", { class: "quiet" });
    const heads = COLUMNS.map(([key, name]) => {
      const button = el("button", { click: () => { sort = key; draw(); } }, name);
      return { key, button, cell: el("th", { scope: "col", class: "num" }, button) };
    });
    const status = el("p", { class: "quiet", role: "status" }, "Reading memory…");
    page.append(status);

    let report: MemoryReport | null = null;
    let sort: Key = "ram";
    let all = false;
    let stopped = false;
    let timer = 0;

    function draw() {
      if (!report) return;
      const { levels, apps } = report;
      const { ram, swap, gpus } = levels;
      gauges.replaceChildren(
        gauge("RAM", "", ram.total, ram.free, segments(apps, "ram")),
        ...gpus.map((g, i) => gauge(gpus.length > 1 ? `VRAM ${i + 1}` : "VRAM", g.name, g.total, g.free,
          // Use per app is known in total, not per card.
          gpus.length === 1 ? segments(apps, "vram") : [])),
        ...(swap.total ? [gauge("Swap", "", swap.total, swap.free, segments(apps, "swap"))] : []));
      if (!gpus.length) gauges.append(el("p", { class: "quiet" }, "VRAM is shown for NVIDIA graphics cards only."));

      models.replaceChildren(...(report.models.length ? report.models.map(modelRow)
        : [el("li", { class: "quiet" }, "No AI model is loaded.")]));

      const sorted = top(apps, sort);
      const shown = all ? sorted : sorted.slice(0, SHORT);
      body.replaceChildren(...shown.map((a, i) => el("tr", {},
        el("th", { scope: "row", title: a.name },
          el("i", { class: `dot ${i < 5 ? `shade-${i}` : "none"}` }), a.name,
          a.processes > 1 ? el("span", { class: "quiet" }, ` ×${a.processes}`) : null),
        ...COLUMNS.map(([key]) => el("td", { class: a[key] ? "num" : "num none" },
          a[key] ? (key === "ram" && a.estimated ? "~" : "") + human(a[key]) : "–")))));
      for (const h of heads) h.cell.setAttribute("aria-sort", h.key === sort ? "descending" : "none");
      more.textContent = all ? "Show fewer" : `Show all ${sorted.length}`;
      more.hidden = sorted.length <= SHORT;
      footnote.textContent = shown.some((a) => a.estimated) ? "~ is an estimate, because the system hides exact figures for these programs." : "";
    }

    async function refresh() {
      // The first reading happens even if the window isn't visible yet.
      if (!report || !document.hidden) {
        try {
          const next = await memory();
          if (stopped) return;
          if (!report) {
            status.remove();
            page.append(gauges, el("h2", {}, "Loaded AI models"), models, el("h2", {}, "Applications"),
              el("table", {}, el("thead", {}, el("tr", {}, el("th", { scope: "col" }, "Name"), ...heads.map((h) => h.cell))), body),
              more, footnote);
          }
          report = next;
          draw();
        } catch (error) {
          if (stopped) return;
          if (!report) status.textContent = `Couldn't read memory: ${error}`;
        }
      }
      timer = window.setTimeout(refresh, REFRESH);
    }
    refresh();
    return () => { stopped = true; clearTimeout(timer); };
  },
};
export default tool;
