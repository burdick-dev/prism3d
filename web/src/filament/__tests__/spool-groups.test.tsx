import { describe, expect, test } from "bun:test";
import { render, screen } from "../../__tests__/as-member";
import type { Group } from "../data/spools";
import { SpoolGroups } from "../my-spools/group";
import { listed } from "./spool-fixtures";

const filament = (name: string) => ({
  id: name.toLowerCase(),
  brand: "Bambu Lab",
  name,
  material: "PLA",
  diameters: [1.75],
  drying: null,
});

const group = (name: string, spools: number): Group => ({
  filament: filament(name),
  spools: Array.from({ length: spools }, (_, index) => listed(`${name.slice(0, 3).toUpperCase()}${index}`, "Black")),
});

// Where the cards land on screen is the browser's to check: e2e/filament.spec.ts packs them into columns.
describe("filament cards", () => {
  test("keep list order in the page, for the keyboard and a screen reader", () => {
    render(<SpoolGroups groups={[group("Long", 5), group("Basic", 1), group("Matte", 1), group("Silk", 1)]} />);

    expect(screen.getAllByRole("heading").map((heading) => heading.textContent)).toEqual([
      "Bambu Lab Long",
      "Bambu Lab Basic",
      "Bambu Lab Matte",
      "Bambu Lab Silk",
    ]);
  });
});
