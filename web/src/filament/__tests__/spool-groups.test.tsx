import { afterEach, beforeEach, describe, expect, spyOn, test } from "bun:test";
import { render, screen } from "@testing-library/react";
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

// The browser lays the page out; here a card is 100px per spool and the stylesheet asks for three columns.
const height = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetHeight");
let styles: ReturnType<typeof spyOn>;

beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
    configurable: true,
    get(this: HTMLElement) {
      return this.querySelectorAll("li").length * 100;
    },
  });
  const real = window.getComputedStyle.bind(window);
  styles = spyOn(window, "getComputedStyle").mockImplementation((element: Element) => {
    const style = real(element);
    if (!element.classList.contains("spool-groups")) return style;
    return {
      columnGap: "20px",
      getPropertyValue: (name: string) => (name === "--columns" ? "3" : style.getPropertyValue(name)),
    } as unknown as CSSStyleDeclaration;
  });
});

afterEach(() => {
  styles.mockRestore();
  if (height) Object.defineProperty(HTMLElement.prototype, "offsetHeight", height);
});

describe("filament cards", () => {
  test("put each card under the shortest column, so a long card leaves no gap beside it", () => {
    render(<SpoolGroups groups={[group("Long", 5), group("Basic", 1), group("Matte", 1), group("Silk", 1)]} />);

    const columns = ["Bambu Lab Long", "Bambu Lab Basic", "Bambu Lab Matte", "Bambu Lab Silk"].map(
      (name) => screen.getByRole("region", { name }).style.gridColumn,
    );
    // Silk goes under Basic, not under Long, which would leave a gap the height of four spools.
    expect(columns).toEqual(["1", "2", "3", "2"]);
  });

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
