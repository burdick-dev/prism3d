import type { LitElement, ReactiveController } from "lit";

type Slot = { column: number; top: number };

/** Pack each card under the shortest column, keeping the original DOM order. */
function pack(heights: readonly number[], columns: number, gap: number): Slot[] {
  const bottoms = Array.from({ length: columns }, () => 0);
  return heights.map((height) => {
    const column = bottoms.indexOf(Math.min(...bottoms));
    const top = bottoms[column] ?? 0;
    bottoms[column] = top + height + gap;
    return { column, top };
  });
}

export class SpoolGroupLayout implements ReactiveController {
  private grid: HTMLElement | null = null;
  private cards: HTMLElement[] = [];
  private observer: ResizeObserver | undefined;

  constructor(private readonly host: LitElement) {
    host.addController(this);
  }

  hostUpdated() {
    if (typeof ResizeObserver === "undefined") return;
    const grid = this.host.querySelector<HTMLElement>(".spool-groups");
    const cards = Array.from(grid?.children ?? []).filter((child) => child instanceof HTMLElement);
    if (this.grid === grid && cards.length === this.cards.length && cards.every((card, i) => card === this.cards[i]))
      return;
    this.hostDisconnected();
    this.grid = grid;
    this.cards = cards;
    if (!grid) return;
    this.arrange();
    this.observer = new ResizeObserver(() => this.arrange());
    this.observer.observe(grid);
    for (const card of cards) this.observer.observe(card);
  }

  hostDisconnected() {
    this.observer?.disconnect();
    this.unpack();
    this.grid = null;
    this.cards = [];
  }

  private arrange() {
    const grid = this.grid;
    if (!grid) return;
    const style = getComputedStyle(grid);
    const columns = Number.parseInt(style.getPropertyValue("--columns"), 10) || 1;
    if (columns < 2) return this.unpack();
    const heights = this.cards.map((card) => card.offsetHeight);
    const slots = pack(heights, columns, Number.parseFloat(style.columnGap) || 0);
    this.cards.forEach((card, index) => {
      const slot = slots[index];
      if (!slot) return;
      card.style.gridColumn = String(slot.column + 1);
      card.style.gridRow = `${Math.round(slot.top) + 1} / span ${Math.max(1, Math.ceil(heights[index] ?? 0))}`;
    });
    grid.dataset["packed"] = "";
  }

  private unpack() {
    if (this.grid) delete this.grid.dataset["packed"];
    for (const card of this.cards) {
      card.style.gridColumn = "";
      card.style.gridRow = "";
    }
  }
}
