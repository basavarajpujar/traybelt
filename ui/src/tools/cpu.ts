import { cpu, type Battery, type BusyApp, type CpuReport, type Part } from "../backend";
import { el, meter, sum } from "../dom";
import type { Tool } from "../tool";

type Key = "cpu" | "gpu" | "seconds";
const REFRESH = 5000;
const SHORT = 12;
const COLUMNS: [Key, string, string][] = [
  ["cpu", "CPU", "Share of the whole processor in use now"],
  ["gpu", "GPU", "Share of the graphics card in use now"],
  ["seconds", "Time used", "Processor time used since it started. One thread kept busy for an hour is one hour."],
];
const KINDS = { processor: "Processor", graphics: "Graphics card", drive: "Drive", memory: "Memory" };
/** Degrees below its limit at which a part counts as hot. */
const CLOSE = 10;

const percent = (n: number) => (n > 0 && n < 1 ? "<1%" : `${Math.round(n)}%`);
const count = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** Such as "4 days" or "1 h 15 min". */
function duration(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  if (hours >= 48) return count(Math.floor(hours / 24), "day");
  if (hours >= 10) return `${hours} h`;
  if (hours) return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
  return minutes ? `${minutes} min` : "<1 min";
}

const top = (apps: BusyApp[], key: Key) => [...apps].sort((a, b) => b[key] - a[key]).filter((a) => a[key] > 0);

function busyMeter(name: string, detail: string, busy: number, apps: BusyApp[], key: "cpu" | "gpu"): HTMLElement {
  const shown = top(apps, key).slice(0, 5);
  const known = sum(shown.map((a) => a[key]));
  // Apps and the total are measured a moment apart, so the parts can slightly exceed the whole.
  const scale = known > busy ? busy / known : 1;
  const parts = shown.map((a, i) => ({ label: a.name, share: a[key] * scale, shade: i, title: `${a.name}: ${percent(a[key])}` }));
  const rest = Math.max(busy - known, 0);
  parts.push({ label: shown.length ? "Everything else" : "Busy", share: rest, shade: shown.length ? 9 : 0, title: `Everything else: ${percent(rest)}` });
  return meter(name, `${percent(busy)} busy`, "", false, detail, parts);
}

function batteryMeter(b: Battery, name: string): HTMLElement {
  const time = b.seconds ? `about ${duration(b.seconds)}` : "";
  const state = b.state === "charging" ? `, charging${time ? `, full in ${time}` : ""}`
    : b.state === "discharging" ? (time ? `, ${time} at this rate` : ", in use") : ", plugged in";
  const detail = [
    b.watts ? `${b.state === "charging" ? "Charging at" : "Using"} ${b.watts.toFixed(b.watts < 10 ? 1 : 0)} W` : "",
    b.health ? `${Math.round(b.health)}% health` : "",
    b.cycles ? count(b.cycles, "cycle") : "",
  ].filter(Boolean).join(" · ");
  const label = percent(b.percent);
  return meter(name, `${label} left`, state, b.percent < 10 && b.state !== "charging", detail, [{ label: "", share: b.percent, shade: 0, title: `${label} left` }]);
}

const isClose = (p: Part) => p.limit !== null && p.celsius >= p.limit - CLOSE;

function partRow(p: Part, slowedSeconds: number | null): HTMLElement {
  const slowed = p.kind === "processor" && slowedSeconds && slowedSeconds >= 60
    ? `Slowed down by heat for ${duration(slowedSeconds)} in total since the computer started` : "";
  return el("li", {},
    el("div", { class: "what" },
      el("strong", {}, KINDS[p.kind]),
      el("span", { class: "quiet" }, [p.name ?? "", slowed].filter(Boolean).join(" · "))),
    p.slowed ? el("span", { class: "tag" }, "Slowing down") : isClose(p) ? el("span", { class: "tag" }, "Close to its limit") : null,
    el("span", { class: "size" }, `${Math.round(p.celsius)} °C`, p.limit ? el("span", { class: "quiet" }, ` of ${Math.round(p.limit)}`) : null));
}

/** What to know first, when something is too hot. */
function warning({ parts, apps }: CpuReport): string {
  const hot = parts.find((p) => p.slowed) ?? parts.find(isClose);
  if (!hot) return "";
  const what = `The ${KINDS[hot.kind].toLowerCase()} is ${hot.slowed ? "slowing itself down to stay cool" : "close to its heat limit"}.`;
  const key = hot.kind === "processor" ? "cpu" : hot.kind === "graphics" ? "gpu" : null;
  const most = key && top(apps, key)[0];
  return most ? `${what} ${most.name} is using it most.` : what;
}

const tool: Tool = {
  id: "cpu",
  title: "CPU, heat & battery",
  order: 15,
  open(page) {
    const status = el("p", { class: "quiet", role: "status" }, "Measuring for a moment…");
    const gauges = el("div", { class: "gauges" });
    const heat = el("ul", { class: "rows" });
    const fans = el("p", { class: "quiet after" });
    const body = el("tbody");
    const more = el("button", { class: "link", click: () => { all = !all; draw(); } });
    const footnote = el("p", { class: "quiet after" });
    const heads = COLUMNS.map(([key, name, title]) => {
      const button = el("button", { title, click: () => { sort = key; draw(); } }, name);
      return { key, button, cell: el("th", { scope: "col", class: "num" }, button) };
    });
    page.append(status);

    let report: CpuReport | null = null;
    let sort: Key = "cpu";
    let all = false;
    let stopped = false;
    let timer = 0;

    function draw() {
      if (!report) return;
      const { apps, gpus, batteries, parts } = report;
      status.textContent = warning(report);
      status.hidden = !status.textContent;
      gauges.replaceChildren(
        ...(batteries ?? []).map((b, i, list) => batteryMeter(b, list.length > 1 ? `Battery ${i + 1}` : "Battery")),
        busyMeter("Processor", `${report.name}, ${count(report.threads, "thread")}`, report.busy, apps, "cpu"),
        ...gpus.map((g, i) => busyMeter(gpus.length > 1 ? `Graphics card ${i + 1}` : "Graphics card",
          [g.name, g.watts === null ? "" : `using ${Math.round(g.watts)} W`].filter(Boolean).join(", "), g.busy,
          // Use per app is known in total, not per card.
          gpus.length === 1 ? apps : [], "gpu")));

      heat.replaceChildren(...(parts.length ? parts.map((p) => partRow(p, report!.slowed_seconds))
        : [el("li", { class: "quiet" }, "This computer doesn't share its temperatures.")]));
      fans.textContent = report.fans.length
        ? `Fans: ${report.fans.map((f) => `${f.name} ${f.rpm === null ? `${f.percent}%` : f.rpm ? `${f.rpm} rpm` : "stopped"}`).join(" · ")}`
        : "This computer doesn't share its fan speeds.";

      const sorted = top(apps, sort);
      const shown = all ? sorted : sorted.slice(0, SHORT);
      const cell = (a: BusyApp, key: Key) => {
        const text = key === "seconds" ? duration(a.seconds) : percent(a[key]);
        const title = key === "cpu" ? `As much as ${a.threads.toFixed(1)} threads kept fully busy` : "";
        return el("td", { class: a[key] ? "num" : "num none", title }, a[key] ? text : "–");
      };
      body.replaceChildren(...shown.map((a, i) => el("tr", {},
        el("th", { scope: "row", title: a.name },
          el("i", { class: `dot ${i < 5 && sort !== "seconds" ? `shade-${i}` : "none"}` }), a.name,
          a.processes > 1 ? el("span", { class: "quiet" }, ` ×${a.processes}`) : null),
        ...COLUMNS.map(([key]) => cell(a, key)))));
      for (const h of heads) h.cell.setAttribute("aria-sort", h.key === sort ? "descending" : "none");
      more.textContent = all ? "Show fewer" : `Show all ${sorted.length}`;
      more.hidden = sorted.length <= SHORT;
      footnote.textContent = [
        "Apps that are idle right now aren't listed.",
        batteries?.length === 0 ? "This computer has no battery." : "",
        gpus.length ? "" : "Graphics card use is shown for NVIDIA cards only.",
      ].filter(Boolean).join(" ");
    }

    async function refresh() {
      // The first reading happens even if the window isn't visible yet.
      if (!report || !document.hidden) {
        try {
          const next = await cpu();
          if (stopped) return;
          if (!report) {
            page.append(gauges, el("h2", {}, "Temperatures"), heat, fans, el("h2", {}, "Busy applications"),
              el("table", {}, el("thead", {}, el("tr", {}, el("th", { scope: "col" }, "Name"), ...heads.map((h) => h.cell))), body),
              more, footnote);
            status.className = "warning";
          }
          report = next;
          draw();
        } catch (error) {
          if (stopped) return;
          if (!report) status.textContent = `Couldn't read the processor: ${error}`;
        }
      }
      timer = window.setTimeout(refresh, REFRESH);
    }
    refresh();
    return () => { stopped = true; clearTimeout(timer); };
  },
};
export default tool;
