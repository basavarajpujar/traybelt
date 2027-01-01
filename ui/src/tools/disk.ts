import { copyText, disk, showInFolder, type Candidate, type DiskReport, type Group } from "../backend";
import { el, gauge, human, sum, toast } from "../dom";
import type { Tool } from "../tool";

const GROUPS: [Group, string, string][] = [
  ["cache", "Caches", "Downloaded or rebuilt again when needed."],
  ["leftover", "Old leftovers", "Logs, trash and old versions. Gone for good once deleted."],
  ["build", "Project build folders", "You can recreate them, but the project won't run until you do."],
  ["model", "AI models", "A large download if you need them again."],
  ["personal", "Your own files", "Only you can judge these."],
];
const date = (seconds: number) => new Date(seconds * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });

// Kept while the window is open, so switching utilities doesn't scan again.
let last: DiskReport | null = null;
let running: Promise<DiskReport> | null = null;

async function act(action: Promise<void>, done: string, failed: string) {
  try {
    await action;
    if (done) toast(done);
  } catch (error) {
    toast(`${failed}: ${error}`);
  }
}

function row(c: Candidate): HTMLElement {
  const notes = [c.note, c.changed ? `${c.group === "model" ? "Downloaded" : "Changed"} ${date(c.changed)}` : ""].filter(Boolean).join(". ");
  return el("li", {},
    el("div", { class: "what" },
      el("strong", { title: c.path }, c.name),
      notes ? el("span", { class: "quiet" }, notes) : null,
      c.command && !c.in_use ? el("code", {}, c.command) : null),
    c.in_use ? el("span", { class: "tag" }, "In use") : null,
    el("span", { class: "size" }, (c.partial ? "over " : "") + human(c.bytes)),
    el("span", { class: "actions" },
      c.command && !c.in_use ? el("button", {
        "aria-label": `Copy command for ${c.name}`,
        click: () => act(copyText(c.command!), "Copied. Paste it in a terminal to run it.", "Couldn't copy"),
      }, "Copy command") : null,
      el("button", { "aria-label": `Show ${c.name} in folder`, click: () => act(showInFolder(c.path), "", "Couldn't open the folder") }, "Show")));
}

const tool: Tool = {
  id: "disk",
  title: "Disk cleanup",
  order: 20,
  open(page) {
    let stopped = false;
    const status = el("p", { class: "quiet", role: "status" });
    const again = el("button", { click: () => scan() }, "Scan again");
    const content = el("div");
    page.append(el("div", { class: "toolbar" }, status, again), content);

    function draw(report: DiskReport) {
      const open = new Set([...content.querySelectorAll<HTMLDetailsElement>("details[open]")].map((d) => d.dataset.group));
      const groups = GROUPS.map(([group, title, about]) => {
        const items = report.candidates.filter((c) => c.group === group);
        return items.length ? el("details", { "data-group": group, open: open.has(group) },
          el("summary", {},
            el("span", { class: "what" }, el("strong", {}, title), el("span", { class: "quiet" }, about)),
            el("span", { class: "size" }, human(sum(items.map((c) => c.bytes))))),
          el("ul", { class: "rows" }, ...items.map(row))) : null;
      });
      content.replaceChildren(
        el("div", { class: "gauges" }, ...report.drives.map((d) => gauge(d.mount, "", d.total, d.free))),
        el("h2", {}, "What you could clear"),
        el("p", {}, "Traybelt never deletes anything. Copy a command and run it yourself if you agree with it."),
        el("p", { class: "quiet" }, report.sees_open_files
          ? "“In use” can miss programs run by other users."
          : "“In use” can miss files that a program has open. Close your apps before clearing anything."),
        ...groups.filter((g) => g !== null));
    }

    async function scan() {
      again.disabled = true;
      status.textContent = "Looking through your home folder. This can take a minute on a full disk…";
      try {
        running ??= disk().finally(() => { running = null; });
        last = await running;
        if (stopped) return;
        draw(last);
        status.textContent = `Scanned at ${new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
      } catch (error) {
        status.textContent = `The scan failed: ${error}`;
      }
      again.disabled = false;
    }
    if (last) {
      draw(last);
      status.textContent = "Results from your last scan";
    } else scan();
    return () => { stopped = true; };
  },
};
export default tool;
