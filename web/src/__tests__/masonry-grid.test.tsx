import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { type CSSProperties, useRef } from "react";
import { useMasonry } from "../masonry";

function Cards({ columns, names }: { columns: number; names: string[] }) {
  const grid = useRef<HTMLDivElement>(null);
  useMasonry(grid, names.join(","));
  return (
    <div ref={grid} style={{ "--columns": columns, columnGap: "12px" } as CSSProperties}>
      {names.map((name) => (
        <button key={name} type="button">
          {name}
        </button>
      ))}
    </div>
  );
}

test("masonry keeps keyboard order and clears old placements when the list returns to one column", async () => {
  const user = userEvent.setup();
  const { rerender } = render(<Cards columns={2} names={["A", "B", "C"]} />);
  const cards = screen.getAllByRole("button");
  // Before cards have a measured height, each still needs one row and the gutter.
  expect(cards.map(({ style }) => [style.gridColumn, style.gridRow])).toEqual([
    ["1", "1 / span 1"],
    ["2", "1 / span 1"],
    ["1", "13 / span 1"],
  ]);
  for (const name of ["A", "B", "C"]) {
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name }));
  }
  rerender(<Cards columns={1} names={["B", "C"]} />);
  for (const card of screen.getAllByRole("button")) {
    expect(card.style.gridColumn).toBe("");
    expect(card.style.gridRow).toBe("");
  }
});
