import { copyText, git, showInFolder, type GitReport, type Repo } from "../backend";
import { act, el } from "../dom";
import type { Tool } from "../tool";

// Kept while the window is open, so there's something to see at once when coming back.
let last: GitReport | null = null;

const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const needsCare = (r: Repo) => Boolean(r.changed || r.unpushed || r.stashes || r.problem);

function work(r: Repo): string {
  if (r.problem) return `Couldn't read it: ${r.problem}`;
  // With one branch checked out and nothing elsewhere, naming it again would only repeat the line below.
  const elsewhere = r.branches.filter((b) => b !== r.branch);
  const where = elsewhere.length > 3 ? ` on ${r.branches.length} branches` : elsewhere.length ? ` on ${r.branches.join(", ")}` : "";
  return [
    r.changed ? `${count(r.changed, "uncommitted change")}` : "",
    r.unpushed ? `${count(r.unpushed, r.has_remote ? "unpushed commit" : "commit")}${where}${r.has_remote ? "" : ", no remote set up"}` : "",
    r.stashes ? count(r.stashes, "stash", "stashes") : "",
  ].filter(Boolean).join(" · ");
}

function about(r: Repo): string {
  const days = r.committed === null ? null : Math.floor((Date.now() / 1000 - r.committed) / 86400);
  const when = days === null ? "no commits yet" : days < 1 ? "last commit today" : days === 1 ? "last commit yesterday"
    : days < 60 ? `last commit ${days} days ago` : `last commit ${new Date(r.committed! * 1000).toLocaleDateString(undefined, { month: "short", year: "numeric" })}`;
  return [
    r.worktree_of ? `worktree of ${r.worktree_of}` : r.submodule_of ? `inside ${r.submodule_of}` : "",
    r.branch ?? "no branch checked out", when,
  ].filter(Boolean).join(" · ");
}

function row(r: Repo): HTMLElement {
  return el("li", {},
    el("div", { class: "what", title: r.path },
      el("strong", {}, r.name),
      needsCare(r) ? el("span", { title: r.branches.join("\n") }, work(r)) : null,
      el("span", { class: "quiet" }, about(r))),
    el("span", { class: "actions" },
      el("button", {
        "aria-label": `Copy command to see details of ${r.name}`, title: r.command,
        click: () => act(copyText(r.command), "Copied. Paste it in a terminal to see the details.", "Couldn't copy"),
      }, "Copy command"),
      el("button", { "aria-label": `Show ${r.name} in folder`, click: () => act(showInFolder(r.path), "", "Couldn't open the folder") }, "Show")));
}

const tool: Tool = {
  id: "git",
  title: "Git projects",
  order: 50,
  open(page) {
    let stopped = false;
    const status = el("p", { class: "quiet", role: "status" }, "Looking for Git projects in your home folder…");
    const again = el("button", { click: () => scan() }, "Check again");
    const content = el("div");
    page.append(el("div", { class: "toolbar" }, status, again), content);

    function draw({ installed, repos }: GitReport) {
      if (!installed) {
        status.textContent = "Git isn't installed.";
        return;
      }
      const care = repos.filter(needsCare);
      const safe = repos.filter((r) => !needsCare(r));
      const open = content.querySelector("details")?.open ?? false;
      status.textContent = !repos.length ? "No Git projects found in your home folder."
        : care.length ? `${care.length} of ${repos.length} have work that's only on this computer` : `All ${repos.length} are committed and pushed`;
      content.replaceChildren(
        el("ul", { class: "rows" }, ...care.map(row)),
        ...(safe.length ? [el("details", { open },
          el("summary", {}, el("span", { class: "what" }, el("strong", {}, "Committed and pushed")), el("span", { class: "size" }, String(safe.length))),
          el("ul", { class: "rows" }, ...safe.map(row)))] : []),
        el("p", { class: "quiet after" }, "Traybelt doesn't go online, so this is as of your last fetch or push. Files that Git ignores aren't counted, and hidden folders aren't searched."));
    }

    async function scan() {
      again.disabled = true;
      try {
        last = await git();
        if (!stopped) draw(last);
      } catch (error) {
        status.textContent = `Couldn't check your projects: ${error}`;
      }
      again.disabled = false;
    }
    if (last) draw(last);
    scan();
    return () => { stopped = true; };
  },
};
export default tool;
