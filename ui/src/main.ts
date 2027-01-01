import { onOpenTool } from "./backend";
import { el } from "./dom";
import type { Tool } from "./tool";

const modules = import.meta.glob<{ default: Tool }>("./tools/*.ts", { eager: true });
const tools = Object.values(modules).map((m) => m.default).sort((a, b) => a.order - b.order);

const page = document.getElementById("page")!;
const list = document.getElementById("tools")!;
const links = new Map(tools.map((t) => [t.id, el("a", { href: `#${t.id}` }, t.title)]));
list.append(...[...links.values()].map((a) => el("li", {}, a)));

let close = () => {};
function show() {
  const tool = tools.find((t) => t.id === location.hash.slice(1)) ?? tools[0];
  close();
  for (const [id, link] of links) {
    if (id === tool.id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  page.replaceChildren(el("h1", {}, tool.title));
  page.scrollTop = 0;
  close = tool.open(page);
}
addEventListener("hashchange", show);
onOpenTool((id) => { location.hash = id; });
show();
