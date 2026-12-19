// Add from invoice (#361): a line's match, counts and kind are changed on a screen of their own, and
// the review and its summary follow. Nothing is stored. The orders are invented.
import { expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import { choose, color, open, REVIEW, review } from "./invoice-fixtures";

const FILAMENT = "GET /api/filament/catalog/filaments/bambu-pla-basic";

const plaBasic = {
  attribution: null,
  owned: {},
  filament: {
    id: "bambu-pla-basic",
    brand: { id: "bambu-lab", name: "Bambu Lab" },
    name: "PLA Basic",
    material: "PLA",
    colors: [
      { id: "bambu-jade", name: "Jade White", hex: "#FFFFFF" },
      { id: "bambu-orange", name: "Orange", hex: "#FF6A13" },
    ],
  },
};

const ocean = { ...color, id: "bambu-ocean", filament: "PLA Matte", color: "Ocean Blue", hex: "#0078BF" };

async function openReview() {
  const opened = await open({ [FILAMENT]: { body: plaBasic } });
  await choose(opened.user);
  await screen.findByRole("heading", { level: 1, name: "Review purchase" });
  return opened;
}

const card = (at: string) => screen.getByRole("article", { name: `Line ${at}` });
const summary = () => screen.getByRole("region", { name: "Import summary" });
const spoolsToAdd = () => within(summary()).getByText(/^\d+ spools?$/).textContent;

test("Change match offers the matched filament's colors, and the line takes the one chosen", async () => {
  const { user, api } = await openReview();

  await user.click(within(card("01")).getByRole("button", { name: "Change match" }));

  expect(screen.getByRole("heading", { level: 1, name: "Choose filament" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Line 01 · Match" })).toBeTruthy();
  expect(
    within(screen.getByRole("region", { name: "Selected line" })).getByText("PLA Basic · Jade White"),
  ).toBeTruthy();
  const orange = await screen.findByRole("button", { name: "PLA Basic · Orange Use this match" });
  expect(screen.queryByRole("button", { name: "Choose later" })).toBeNull();
  expect(api.sent("GET", "/api/filament/catalog/filaments/bambu-pla-basic")).toHaveLength(1);
  await user.click(orange);

  expect(screen.getByRole("heading", { level: 1, name: "Review purchase" })).toBeTruthy();
  expect(within(card("01")).getByText("PLA Basic · Orange")).toBeTruthy();
  expect(
    within(card("01")).getByText("2 per pack × 2 packs = 4 spools · USD 72.00 net · USD 18.00 per spool"),
  ).toBeTruthy();
  expect(spoolsToAdd()).toBe("5 spools");
});

test("an unmatched line chooses from the file's candidates, and Choose later leaves it to be chosen", async () => {
  const unmatched = { ...review.lines[1], match: { kind: "unmatched" as const, candidates: [ocean] } };
  const { user } = await open({ [REVIEW]: { body: { ...review, lines: [review.lines[0], unmatched] } } });
  await choose(user);
  await screen.findByRole("heading", { level: 1, name: "Review purchase" });

  // Said to be filament, as it already is, it still offers the file's candidates.
  await user.click(within(card("02")).getByRole("button", { name: "Change line kind" }));
  await user.click(screen.getByRole("button", { name: "Treat as filament" }));
  await user.click(within(card("02")).getByRole("button", { name: "Choose filament" }));
  expect(screen.getByRole("button", { name: "PLA Matte · Ocean Blue Use this match" })).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "Selected line" })).getByText("To be chosen")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "PLA Matte · Ocean Blue Use this match" }));

  expect(within(card("02")).getByText("02 / Matched")).toBeTruthy();
  expect(within(card("02")).getByText("PLA Matte · Ocean Blue")).toBeTruthy();
  await user.click(within(card("02")).getByRole("button", { name: "Change match" }));
  await user.click(screen.getByRole("button", { name: "Choose later" }));
  expect(within(card("02")).getByText("To be chosen")).toBeTruthy();
  await user.click(within(card("02")).getByRole("button", { name: "Choose filament" }));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(within(card("02")).getByText("To be chosen")).toBeTruthy();

  // Left out after Choose later, it stays out.
  await user.click(within(card("02")).getByRole("button", { name: "Change line kind" }));
  await user.click(screen.getByRole("button", { name: "Not filament" }));
  expect(within(card("02")).getByText(/Excluded from import$/)).toBeTruthy();
  expect(spoolsToAdd()).toBe("4 spools");
});

test("Edit count works out the spools and each one's price, and applies only on Done", async () => {
  const { user } = await openReview();

  await user.click(within(card("01")).getByRole("button", { name: "Edit count" }));
  expect(screen.getByRole("heading", { level: 1, name: "Check quantities" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Multipack · Line 01" })).toBeTruthy();
  expect(screen.getByRole<HTMLInputElement>("spinbutton", { name: "Pack size" }).value).toBe("2");
  await user.click(screen.getByRole("button", { name: "Increase Quantity" }));

  expect(screen.getByText("2 × 3 = 6 spools")).toBeTruthy();
  expect(screen.getByText("USD 72.00 net ÷ 6 = USD 12.00 each")).toBeTruthy();
  const totals = screen.getByRole("region", { name: "Calculated totals" });
  expect(within(totals).getByText("7 spools")).toBeTruthy();
  const quantity = screen.getByRole("spinbutton", { name: "Quantity" });
  await user.clear(quantity);
  const tooMany = "Enter whole numbers from 1, for at most 9,999 spools.";
  expect(screen.getByText(tooMany)).toBeTruthy();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Done" }).disabled).toBe(true);
  // 5,000 packs of 2 is more spools than the service reads from one line.
  await user.type(quantity, "5000");
  expect(screen.getByText(tooMany)).toBeTruthy();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Done" }).disabled).toBe(true);
  await user.clear(quantity);
  await user.type(quantity, "3");
  await user.click(screen.getByRole("button", { name: "Done" }));

  expect(
    within(card("01")).getByText("2 per pack × 3 packs = 6 spools · USD 72.00 net · USD 12.00 per spool"),
  ).toBeTruthy();
  expect(spoolsToAdd()).toBe("7 spools");

  await user.click(within(card("02")).getByRole("button", { name: "Edit count" }));
  expect(screen.getByRole("heading", { name: "Single rolls · Line 02" })).toBeTruthy();
  expect(screen.queryByRole("spinbutton", { name: "Pack size" })).toBeNull();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Decrease Quantity" }).disabled).toBe(true);
  await user.click(screen.getByRole("button", { name: "Increase Quantity" }));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(spoolsToAdd()).toBe("7 spools");
});

test("a line read as not filament can be turned on, and off again", async () => {
  const { user } = await openReview();

  await user.click(within(card("03")).getByRole("button", { name: "Change line kind" }));
  expect(screen.getByRole("heading", { level: 1, name: "Change line kind" })).toBeTruthy();
  expect(screen.getByText("Line 03 / 2 × USD 12.00")).toBeTruthy();
  const included = screen.getByRole("region", { name: "If included" });
  expect(within(included).getByText(/^2 unmatched spools · USD 24.00\./)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Treat as filament" }));

  expect(within(card("03")).getByText("03 / Unmatched")).toBeTruthy();
  expect(within(card("03")).getByText("2 spools · USD 24.00 net · USD 12.00 per spool")).toBeTruthy();
  expect(spoolsToAdd()).toBe("7 spools");
  expect(within(summary()).getByText("USD 120.00")).toBeTruthy();

  await user.click(within(card("03")).getByRole("button", { name: "Change line kind" }));
  expect(screen.getByRole("region", { name: "If excluded" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Not filament" }));
  expect(within(card("03")).getByText("2 × USD 12.00 · Excluded from import")).toBeTruthy();
  expect(spoolsToAdd()).toBe("5 spools");
  expect(within(summary()).getByText("USD 96.00")).toBeTruthy();
});

test("a matched line's filament the catalog no longer has offers no match", async () => {
  const { user } = await open({ [FILAMENT]: { status: 404 } });
  await choose(user);
  await screen.findByRole("heading", { level: 1, name: "Review purchase" });

  await user.click(within(card("01")).getByRole("button", { name: "Change match" }));

  expect(await screen.findByText("The catalog has no likely match.")).toBeTruthy();
});

test("a catalog that can't be read says so on Choose filament", async () => {
  const { user } = await open({ [FILAMENT]: { status: 500 } });
  await choose(user);
  await screen.findByRole("heading", { level: 1, name: "Review purchase" });

  await user.click(within(card("01")).getByRole("button", { name: "Change match" }));

  expect((await screen.findByRole("alert")).textContent).toBe("The catalog couldn’t be read. Cancel, then try again.");
  expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
});

test("a multipack left out says how many spools it would add again", async () => {
  const multipack = { ...review.lines[1], pack: 2, quantity: 2, spools: 4 };
  const { user } = await open({ [REVIEW]: { body: { ...review, lines: [multipack] } } });
  await choose(user);
  await screen.findByRole("heading", { level: 1, name: "Review purchase" });

  await user.click(within(card("01")).getByRole("button", { name: "Change line kind" }));
  await user.click(screen.getByRole("button", { name: "Not filament" }));
  await user.click(within(card("01")).getByRole("button", { name: "Change line kind" }));

  expect(within(screen.getByRole("region", { name: "If included" })).getByText(/^4 unmatched spools/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Treat as filament" }));
  expect(spoolsToAdd()).toBe("4 spools");
});
