import { afterEach, describe, expect, test } from "bun:test";
import { render } from "@testing-library/react";
import { useRef } from "react";
import { pack, useMasonry } from "../masonry";

describe("masonry packing", () => {
  test("puts each card under the shortest column, leftmost on a tie, in list order", () => {
    // 300 and 100 start the two columns; 200 goes under the 100, then 50 under the 300.
    expect(pack([300, 100, 200, 50], 2, 20)).toEqual([
      { column: 0, top: 0 },
      { column: 1, top: 0 },
      { column: 1, top: 120 },
      { column: 0, top: 320 },
    ]);
  });

  test("fills three columns before stacking any of them", () => {
    expect(pack([100, 100, 100, 100], 3, 10).map((slot) => slot.column)).toEqual([0, 1, 2, 0]);
  });

  test("stacks everything in one column", () => {
    expect(pack([100, 50], 1, 20)).toEqual([
      { column: 0, top: 0 },
      { column: 0, top: 120 },
    ]);
  });
});

const heights: Record<string, number> = { a: 300, b: 100, c: 200 };
const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetHeight");

afterEach(() => {
  if (offsetHeight) Object.defineProperty(HTMLElement.prototype, "offsetHeight", offsetHeight);
});

function Grid({ columns }: { columns: string }) {
  const grid = useRef<HTMLElement>(null);
  useMasonry(grid, "a b c");
  return (
    <section ref={grid} style={{ display: "grid", gridTemplateColumns: columns, columnGap: "20px" }}>
      {["a", "b", "c"].map((id) => (
        <article key={id} id={id} />
      ))}
    </section>
  );
}

describe("a masonry grid", () => {
  test("places its cards when the stylesheet gives it two columns, keeping them in list order", () => {
    Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
      configurable: true,
      get(this: HTMLElement) {
        return heights[this.id] ?? 0;
      },
    });
    const { container } = render(<Grid columns="1fr 1fr" />);
    const grid = container.querySelector("section") as HTMLElement;
    const cards = Array.from(grid.children) as HTMLElement[];
    expect(cards.map((card) => card.id)).toEqual(["a", "b", "c"]);
    expect(cards.map((card) => [card.style.gridColumn, card.style.gridRow])).toEqual([
      ["1", "1 / span 300"],
      ["2", "1 / span 100"],
      ["2", "121 / span 200"],
    ]);
    expect(grid.dataset.packed).toBe("");
  });

  test("leaves a single column in normal flow", () => {
    const { container } = render(<Grid columns="1fr" />);
    const grid = container.querySelector("section") as HTMLElement;
    expect(grid.dataset.packed).toBeUndefined();
    expect((grid.firstElementChild as HTMLElement).style.gridRow).toBe("");
  });
});
