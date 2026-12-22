// Add from invoice (#361): a bundle whose colors the receipt doesn't name is one row per spool, each
// color chosen on a screen of its own, and its count, from the name or entered. The orders are invented.
import { expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import type userEvent from "@testing-library/user-event";
import { nth } from "../../__tests__/items";
import type { InvoiceLine } from "../data/invoice";
import { choose, color, line, open, REVIEW, review } from "./invoice-fixtures";

type User = ReturnType<typeof userEvent.setup>;

const asa = (id: string, name: string, hex: string) => ({
  ...color,
  id,
  filament_id: "prusament-asa",
  brand: "Prusament",
  filament: "ASA",
  material: "ASA",
  color: name,
  hex,
});

const bundle = (changes: Partial<InvoiceLine>) =>
  line({
    name: "Prusament ASA Color Bundle 5+1 FREE",
    detail: null,
    quantity: 1,
    pack: 6,
    spools: 6,
    total: 154.99,
    price_each: 25.83,
    color: null,
    code: null,
    net_grams: null,
    bought_as: "spool",
    match: {
      kind: "bundle",
      candidates: [
        asa("asa-orange", "Prusa Orange", "#FF7A1A"),
        asa("asa-black", "Galaxy Black", "#333333"),
        // A catalog color the maker gave no name.
        { ...asa("asa-plain", "", "#DDDDDD"), color: null },
      ],
    },
    ...changes,
  });

const starter = bundle({ name: "PLA Starter Bundle", pack: null, spools: null, price_each: null, total: 59.99 });
const single = line({ quantity: 1, pack: 1, spools: 1, total: 60, price_each: 60 });

async function openBundle(lines: InvoiceLine[]) {
  const spools = lines.reduce((sum, each) => sum + (each.spools ?? 0), 0);
  const opened = await open({ [REVIEW]: { body: { ...review, vendor: "prusa", lines, spools } } });
  await choose(opened.user);
  await screen.findByRole("heading", { level: 1, name: "Review purchase" });
  return opened.user;
}

const card = (at: string) => screen.getByRole("article", { name: `Line ${at}` });
const summary = () => screen.getByRole("region", { name: "Import summary" });
const spoolsToAdd = () => within(summary()).getByText(/^\d+ spools?$/).textContent;
const rows = (at = "01") => within(card(at)).queryAllByRole("button", { name: /^Spool \d+:/ });

async function setCount(user: User, value: string) {
  const field = screen.getByRole("spinbutton", { name: "Spools" });
  await user.clear(field);
  if (value) await user.type(field, value);
}

test("each spool's color is chosen on its own screen, from the bundle's brand and material", async () => {
  const user = await openBundle([bundle({})]);

  expect(within(card("01")).getByText("01 / Bundle · Qty 1")).toBeTruthy();
  expect(within(card("01")).getByText("USD 154.99 total")).toBeTruthy();
  expect(
    within(card("01")).getByText("The name suggests 6 spools. The total is shared evenly, free spools included."),
  ).toBeTruthy();
  expect(within(card("01")).getByText("USD 25.83")).toBeTruthy();
  expect(rows().map((row) => row.getAttribute("aria-label"))).toEqual(
    [1, 2, 3, 4, 5, 6].map((n) => `Spool ${n}: To be chosen. Choose a color`),
  );

  await user.click(nth(rows(), 1));
  expect(screen.getByRole("heading", { level: 1, name: "Choose a color" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Spool 2 · Prusament ASA" })).toBeTruthy();
  expect(screen.getByText("Only Prusament ASA colors are shown. This changes one roll, not its price.")).toBeTruthy();
  const selected = screen.getByRole("region", { name: "Selected spool" });
  expect(within(selected).getByText("To be chosen")).toBeTruthy();
  expect(within(selected).getByText("USD 25.83")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Galaxy Black" }));

  expect(screen.getByRole("heading", { level: 1, name: "Review purchase" })).toBeTruthy();
  expect(nth(rows(), 1).getAttribute("aria-label")).toBe("Spool 2: Galaxy Black. Choose a color");
  await user.click(nth(rows(), 0));
  await user.click(screen.getByRole("button", { name: "Prusa Orange" }));
  expect(nth(rows(), 0).getAttribute("aria-label")).toBe("Spool 1: Prusa Orange. Choose a color");
  expect(nth(rows(), 1).getAttribute("aria-label")).toBe("Spool 2: Galaxy Black. Choose a color");
  await user.click(nth(rows(), 1));
  expect(within(screen.getByRole("region", { name: "Selected spool" })).getByText("Galaxy Black")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(nth(rows(), 1).getAttribute("aria-label")).toBe("Spool 2: Galaxy Black. Choose a color");
  await user.click(nth(rows(), 1));
  await user.click(screen.getByRole("button", { name: "Choose later" }));
  expect(nth(rows(), 1).getAttribute("aria-label")).toBe("Spool 2: To be chosen. Choose a color");
  await user.click(nth(rows(), 2));
  await user.click(screen.getByRole("button", { name: "ASA" }));
  expect(nth(rows(), 2).getAttribute("aria-label")).toBe("Spool 3: ASA. Choose a color");
  expect(spoolsToAdd()).toBe("6 spools");
});

test("a bundle's count is changed on its own screen, and fewer spools drop the last rows' colors", async () => {
  const user = await openBundle([bundle({}), single]);

  await user.click(nth(rows(), 4));
  await user.click(screen.getByRole("button", { name: "Prusa Orange" }));
  await user.click(within(card("01")).getByRole("button", { name: "Change count" }));
  expect(screen.getByRole("heading", { level: 1, name: "How many spools?" })).toBeTruthy();
  expect(screen.getByText("6 spools")).toBeTruthy();
  expect(screen.getByRole<HTMLInputElement>("spinbutton", { name: "Spools" }).value).toBe("6");
  await setCount(user, "");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save count" }).disabled).toBe(true);
  await setCount(user, "10000");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save count" }).disabled).toBe(true);
  expect(screen.getByText("Enter whole numbers from 1, for at most 9,999 spools.")).toBeTruthy();
  await setCount(user, "4");
  await user.click(screen.getByRole("button", { name: "Save count" }));

  expect(rows()).toHaveLength(4);
  expect(within(card("01")).getByText("4 spools")).toBeTruthy();
  expect(within(card("01")).getByText("USD 38.75")).toBeTruthy();
  expect(within(card("01")).getByText("The total is shared evenly, free spools included.")).toBeTruthy();
  expect(spoolsToAdd()).toBe("5 spools");

  await user.click(within(card("01")).getByRole("button", { name: "Change count" }));
  await user.click(screen.getByRole("button", { name: "Increase Spools" }));
  await user.click(screen.getByRole("button", { name: "Increase Spools" }));
  await user.click(screen.getByRole("button", { name: "Save count" }));
  expect(nth(rows(), 4).getAttribute("aria-label")).toBe("Spool 5: To be chosen. Choose a color");

  await user.click(within(card("01")).getByRole("button", { name: "Change count" }));
  await user.click(screen.getByRole("button", { name: "Decrease Spools" }));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(rows()).toHaveLength(6);
});

test("a bundle whose name gives no count asks for one, and isn't counted until it has one", async () => {
  const user = await openBundle([starter, single]);
  const note = "PLA Starter Bundle isn’t counted until you enter the quantity.";

  expect(within(card("01")).getByText("How many spools?")).toBeTruthy();
  expect(within(card("01")).getByText(/No count was printed on the receipt/)).toBeTruthy();
  expect(rows()).toHaveLength(0);
  expect(within(summary()).getByText(note)).toBeTruthy();
  expect(spoolsToAdd()).toBe("1 spool");

  await user.click(within(card("01")).getByRole("button", { name: "Enter count" }));
  expect(screen.getByRole<HTMLInputElement>("spinbutton", { name: "Spools" }).value).toBe("");
  await user.click(screen.getByRole("button", { name: "Increase Spools" }));
  expect(screen.getByRole<HTMLInputElement>("spinbutton", { name: "Spools" }).value).toBe("1");
  await setCount(user, "");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save count" }).disabled).toBe(true);
  expect(screen.queryByRole("button", { name: "Clear count" })).toBeNull();
  await setCount(user, "3");
  await user.click(screen.getByRole("button", { name: "Save count" }));

  expect(rows()).toHaveLength(3);
  expect(within(card("01")).getByText("USD 20.00")).toBeTruthy();
  expect(spoolsToAdd()).toBe("4 spools");
  expect(within(summary()).queryByText(note)).toBeNull();

  await user.click(within(card("01")).getByRole("button", { name: "Change count" }));
  await user.click(screen.getByRole("button", { name: "Clear count" }));
  expect(rows()).toHaveLength(0);
  expect(within(summary()).getByText(note)).toBeTruthy();
});

test("one bundle is open at a time, and uncounted ones are each named, even two of the same name", async () => {
  const user = await openBundle([
    { ...starter, name: "ASA Bundle", total: 4.27 },
    { ...starter, total: 0.029 },
    starter,
  ]);
  const named = () => within(summary()).queryAllByText(/isn’t counted until you enter the quantity/);
  expect(named()).toHaveLength(3);
  expect(within(card("02")).queryByRole("button", { name: "Enter count" })).toBeNull();

  for (const [at, name] of ["01", "02", "03"].entries()) {
    const toggle = within(card(name)).queryByRole("button", { name: `${name} / Bundle ›` });
    if (toggle) await user.click(toggle);
    expect(screen.getAllByRole("button", { name: "Enter count" })).toHaveLength(1);
    await user.click(within(card(name)).getByRole("button", { name: "Enter count" }));
    await setCount(user, "2");
    await user.click(screen.getByRole("button", { name: "Save count" }));
    expect(named()).toHaveLength(2 - at);
  }

  // Shared as the service does: divided, then half a cent rounding up.
  expect(within(card("03")).getByText("USD 30.00")).toBeTruthy();
  await user.click(within(card("01")).getByRole("button", { name: "01 / Bundle ›" }));
  expect(within(card("01")).getByText("USD 2.14")).toBeTruthy();
  await user.click(within(card("02")).getByRole("button", { name: "02 / Bundle ›" }));
  expect(within(card("02")).getByText("USD 0.01")).toBeTruthy();
  expect(spoolsToAdd()).toBe("6 spools");
});

test("a total too large for ordinary money still shares among the bundle's spools", async () => {
  await openBundle([bundle({ total: 1.2e21, pack: 2, spools: 2 })]);

  expect(within(card("01")).getByText("USD 600000000000000000000.00")).toBeTruthy();
});

test("a total near the largest number still shares without overflowing", async () => {
  await openBundle([bundle({ total: 1e308, pack: 2, spools: 2 })]);

  // Money past 1e21 is written with an exponent; what matters is that it is not Infinity.
  expect(within(card("01")).getByText("USD 5e+307")).toBeTruthy();
});

test("a total past 2^53 cents keeps its cents when shared", async () => {
  await openBundle([bundle({ total: 27021597764222980, pack: 3, spools: 3 })]);

  expect(within(card("01")).getByText("USD 9007199254740994.00")).toBeTruthy();
});
