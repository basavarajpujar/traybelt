/** A utility. Put one in `tools/`, export it as default, and it appears in the sidebar. */
export interface Tool {
  /** Used in the address (#id) and by the tray menu. */
  id: string;
  title: string;
  order: number;
  /** Fill the page. Return a function that stops timers when the person leaves. */
  open(page: HTMLElement): () => void;
}
