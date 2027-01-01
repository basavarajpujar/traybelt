// Small helpers shared by every utility. Text is always set as text, never as HTML.

type Child = Node | string | null | false;

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K, attrs: Record<string, string | EventListener | boolean> = {}, ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs)) {
    if (typeof value === "function") node.addEventListener(key, value);
    else if (value === true) node.setAttribute(key, "");
    else if (value !== false) node.setAttribute(key, value);
  }
  node.append(...children.filter((c): c is Node | string => c !== null && c !== false));
  return node;
}

export function human(bytes: number): string {
  if (bytes >= 2 ** 30) return `${(bytes / 2 ** 30).toFixed(1)} GB`;
  if (bytes >= 2 ** 20) return `${(bytes / 2 ** 20).toFixed(0)} MB`;
  return `${(bytes / 1024).toFixed(0)} KB`;
}

export const sum = (values: number[]) => values.reduce((a, b) => a + b, 0);

export interface Segment { label: string; bytes: number; shade: number }

/** One bar: what fills it, then the space left. */
export function gauge(name: string, detail: string, total: number, free: number, segments: Segment[] = []): HTMLElement {
  const used = Math.max(total - free, 0);
  const known = sum(segments.map((s) => s.bytes));
  // Shared memory can make the parts add up to slightly more than the whole.
  const scale = known > used && known > 0 ? used / known : 1;
  const parts = [...segments.map((s) => ({ ...s, bytes: s.bytes * scale }))];
  parts.push({ label: segments.length ? "Everything else" : "Used", bytes: Math.max(used - known * scale, 0), shade: segments.length ? 9 : 0 });
  const low = total > 0 && free / total < 0.1;
  const bar = el("div", { class: "bar", "aria-hidden": "true" });
  for (const part of parts) {
    const share = (part.bytes / total) * 100;
    if (share < 0.3) continue;
    const seg = el("span", { class: `seg shade-${part.shade}`, title: `${part.label}: ${human(part.bytes)}` }, share > 14 ? part.label : "");
    seg.style.width = `${share}%`;
    bar.append(seg);
  }
  return el("section", { class: "gauge" },
    el("div", { class: "gauge-head" },
      el("h2", {}, name),
      el("p", {}, el("strong", { class: low ? "low" : "" }, `${human(free)} left`), ` of ${human(total)}`),
      detail ? el("p", { class: "quiet" }, detail) : null),
    bar);
}

let timer = 0;
export function toast(text: string) {
  const box = document.getElementById("toast")!;
  box.textContent = text;
  box.classList.add("show");
  clearTimeout(timer);
  timer = window.setTimeout(() => box.classList.remove("show"), 3500);
}

/** Run an action from a button and say how it went. */
export async function act(action: Promise<void>, done: string, failed: string) {
  try {
    await action;
    if (done) toast(done);
  } catch (error) {
    toast(`${failed}: ${error}`);
  }
}
