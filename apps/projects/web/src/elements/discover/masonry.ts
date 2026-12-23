import type { LitElement, ReactiveController } from "lit";

/** Repack using measured sizes, without changing reading or keyboard order. */
export class Masonry implements ReactiveController {
  private resize: ResizeObserver | undefined;
  private grid: HTMLElement | null = null;
  private cards: Element[] = [];

  constructor(private readonly host: LitElement) {
    host.addController(this);
  }

  hostUpdated() {
    const grid = this.host.querySelector<HTMLElement>(".projects-discover-view-gallery");
    const cards = Array.from(grid?.children ?? []);
    if (grid === this.grid && sameCards(cards, this.cards)) return;
    this.resize?.disconnect();
    this.grid = grid;
    this.cards = cards;
    if (!grid || typeof ResizeObserver === "undefined") return;
    arrange(grid);
    this.resize = new ResizeObserver(() => {
      if (this.grid === grid) arrange(grid);
    });
    this.resize.observe(grid);
    for (const card of cards) this.resize.observe(card);
  }

  hostDisconnected() {
    this.resize?.disconnect();
    this.grid = null;
    this.cards = [];
  }
}

function sameCards(current: Element[], previous: Element[]) {
  return current.length === previous.length && current.every((card, index) => card === previous[index]);
}

function arrange(grid: HTMLElement) {
  const style = getComputedStyle(grid);
  const columns = Number.parseInt(style.getPropertyValue("--discover-columns"), 10) || 1;
  const gap = Number.parseFloat(style.columnGap) || 0;
  const cards = Array.from(grid.children).filter((card): card is HTMLElement => card instanceof HTMLElement);
  const slots = gridSlots(
    cards.map((card) => card.offsetHeight),
    columns,
    gap,
  );
  cards.forEach((card, index) => {
    Object.assign(card.style, slots[index]);
  });
  grid.toggleAttribute("data-packed", columns > 1);
}

export function gridSlots(heights: readonly number[], columns: number, gap: number) {
  if (columns < 2) return heights.map(() => ({ gridColumn: "", gridRow: "" }));
  const bottoms = Array.from({ length: columns }, () => 0);
  return heights.map((height) => {
    const top = Math.min(...bottoms);
    const column = bottoms.indexOf(top);
    bottoms[column] = top + height + gap;
    return { gridColumn: String(column + 1), gridRow: `${Math.round(top) + 1} / span ${Math.max(1, height)}` };
  });
}
