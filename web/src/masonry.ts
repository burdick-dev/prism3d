import { type RefObject, useLayoutEffect } from "react";
import { pack, type Slot } from "../../shared/web/src/masonry";

export { pack };

/**
 * Packs a grid's children into masonry columns, packing again when any card or the grid changes
 * size. The stylesheet's --columns decides how many columns there are; the cards stay in list order in the
 * page, so the keyboard and a screen reader still follow the list. `key` changes when the list does.
 */
export function useMasonry(grid: RefObject<HTMLElement | null>, key: string) {
  useLayoutEffect(() => {
    const element = grid.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const arrange = () => {
      const cards = Array.from(element.children) as HTMLElement[];
      const style = getComputedStyle(element);
      // The declared count, not the grid's tracks: cards placed in a third column leave an
      // implicit track behind when the window narrows to two.
      const columns = Number.parseInt(style.getPropertyValue("--columns"), 10) || 1;
      if (columns < 2) return unpack(element, cards);
      const gap = Number.parseFloat(style.columnGap) || 0;
      const slots = pack(
        cards.map((card) => card.offsetHeight),
        columns,
        gap,
      );
      cards.forEach((card, index) => {
        const slot = slots[index] as Slot;
        card.style.gridColumn = String(slot.column + 1);
        card.style.gridRow = `${Math.round(slot.top) + 1} / span ${Math.max(1, Math.ceil(card.offsetHeight))}`;
      });
      element.dataset["packed"] = "";
    };
    arrange();
    const observer = new ResizeObserver(arrange);
    observer.observe(element);
    for (const card of Array.from(element.children)) observer.observe(card);
    return () => {
      observer.disconnect();
      unpack(element, Array.from(element.children) as HTMLElement[]);
    };
  }, [grid, key]);
}

function unpack(element: HTMLElement, cards: HTMLElement[]) {
  delete element.dataset["packed"];
  for (const card of cards) {
    card.style.gridColumn = "";
    card.style.gridRow = "";
  }
}
