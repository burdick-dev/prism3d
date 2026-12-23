import type { Target } from "./address";

/** Bookmark targets may arrive after an installed contribution finishes loading. */
export function revealBookmark(root: HTMLElement, id: Target) {
  const signal = new AbortController();
  const find = new MutationObserver(focus);
  let size: ResizeObserver | undefined;
  function stop() {
    signal.abort();
    find.disconnect();
    size?.disconnect();
  }
  function focus() {
    const target = root.querySelector<HTMLElement>(`#${id}`);
    if (!target || target.closest("[hidden]")) return;
    find.disconnect();
    target.focus({ preventScroll: true });
    const reveal = () => target.scrollIntoView({ block: "start" });
    reveal();
    const columns = target.closest(".settings-page-columns");
    if (columns && typeof ResizeObserver !== "undefined") {
      size = new ResizeObserver(reveal);
      size.observe(columns);
    }
    target.addEventListener("blur", stop, { signal: signal.signal });
  }
  for (const event of ["pointerdown", "wheel", "keydown", "touchstart"]) {
    root.ownerDocument.defaultView?.addEventListener(event, stop, { signal: signal.signal, passive: true });
  }
  find.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ["hidden"] });
  focus();
  return stop;
}
