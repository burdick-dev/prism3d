import { pack } from "../../../../../../shared/web/src/masonry";

function arrange(grid: HTMLElement) {
  const children = cards(grid);
  const style = getComputedStyle(grid);
  const columns = Number.parseInt(style.getPropertyValue("--columns"), 10) || 1;
  const gap = Number.parseFloat(style.columnGap) || 0;
  const heights = children.map((child) => child.offsetHeight);
  const slots = columns > 1 ? pack(heights, columns, gap) : [];

  grid.toggleAttribute("data-packed", columns > 1);
  children.forEach((child, index) => {
    const slot = slots[index];
    const column = slot ? String(slot.column + 1) : "";
    const row = slot ? `${Math.round(slot.top) + 1} / span ${Math.max(1, Math.ceil(heights[index] ?? 0))}` : "";
    if (child.style.gridColumn !== column) child.style.gridColumn = column;
    if (child.style.gridRow !== row) child.style.gridRow = row;
  });
}

function cards(grid: Element) {
  return Array.from(grid.children).filter((child): child is HTMLElement => child instanceof HTMLElement);
}

type ResizeEntries = readonly Pick<ResizeObserverEntry, "target">[];
type SizeObserver = Pick<ResizeObserver, "observe" | "unobserve" | "disconnect">;
type WatchSize = (changed: (entries: ResizeEntries) => void) => SizeObserver | undefined;

const watchSize: WatchSize = (changed) =>
  typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(changed);

/** Observe the direct children, including publications that arrive after the fleet is placed. */
export class Masonry {
  private readonly resize;
  private membership =
    typeof MutationObserver === "undefined" ? undefined : new MutationObserver(this.onChildren.bind(this));
  private readonly grids = new Map<HTMLElement, ReadonlySet<HTMLElement>>();

  constructor(observeSize: WatchSize = watchSize) {
    this.resize = observeSize(this.onResize.bind(this));
  }

  use(fleet: HTMLElement) {
    const visible = new Set(fleet.querySelectorAll<HTMLElement>(".printers-fleet-cards, .printers-fleet-camera-grid"));
    for (const grid of this.grids.keys()) {
      if (visible.has(grid)) continue;
      this.resize?.unobserve(grid);
      for (const card of this.grids.get(grid) ?? []) this.resize?.unobserve(card);
      this.grids.delete(grid);
    }
    if (visible.size !== this.grids.size) this.observe(visible);
  }

  disconnect() {
    this.resize?.disconnect();
    this.membership?.disconnect();
    this.grids.clear();
  }

  private observe(visible: Iterable<HTMLElement>) {
    this.membership?.disconnect();
    for (const grid of visible) {
      this.membership?.observe(grid, { childList: true });
      this.resize?.observe(grid);
      this.sync(grid);
    }
  }

  private sync(grid: HTMLElement) {
    const present = new Set(cards(grid));
    const previous = this.grids.get(grid) ?? new Set();
    for (const old of previous) if (!present.has(old)) this.resize?.unobserve(old);
    for (const card of present) if (!previous.has(card)) this.resize?.observe(card);
    this.grids.set(grid, present);
    arrange(grid);
  }

  private onChildren(records: MutationRecord[]) {
    for (const grid of new Set(records.map(({ target }) => target))) {
      if (grid instanceof HTMLElement && this.grids.has(grid)) this.sync(grid);
    }
  }

  private onResize(entries: ResizeEntries) {
    const grids = new Set<HTMLElement>();
    for (const { target } of entries) {
      const grid = target.matches(".printers-fleet-cards, .printers-fleet-camera-grid") ? target : target.parentElement;
      if (grid instanceof HTMLElement && this.grids.has(grid)) grids.add(grid);
    }
    for (const grid of grids) arrange(grid);
  }
}
