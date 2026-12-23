import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { bundle, nozzle, review, starter, unmatched } from "../../../invoice/__tests__/samples";
import { article, button, openReview, pageTitle, panel, REVIEW } from "./fixture";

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

const inLine = (at: string, name: string | RegExp) =>
  within(article(at)).getByRole<HTMLButtonElement>("button", { name });
const summary = () =>
  within(panel("Import summary"))
    .getAllByRole("definition")
    .map((field) => field.textContent);

test("matching a known filament uses catalog colors without changing reviewed counts or totals", async () => {
  const { user } = await openReview({ [FILAMENT]: { body: plaBasic } });
  await user.click(inLine("01", "Change match"));
  const orange = await screen.findByRole("button", { name: "PLA Basic · Orange Use this match" });
  expect(screen.queryByRole("button", { name: "Choose later" })).toBeNull();
  await user.click(orange);
  expect(summary()).toEqual(["5 spools", "USD 96.00"]);
  await user.click(inLine("01", "Change match"));
  expect(within(panel("Selected line")).getByText("PLA Basic · Orange").tagName).toBe("STRONG");
});

test("a catalog outage shows an alert, and retry can recover without losing the match draft", async () => {
  let available = false;
  const { user } = await openReview({ [FILAMENT]: () => (available ? { body: plaBasic } : { status: 502 }) });
  await user.click(inLine("01", "Change match"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("catalog");
  available = true;
  await user.click(button("Retry catalog"));
  await screen.findByRole("button", { name: "PLA Basic · Orange Use this match" });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a catalog match no longer present does not clear the current reviewed color", async () => {
  const { user } = await openReview({ [FILAMENT]: { status: 404 } });
  await user.click(inLine("01", "Change match"));
  await pageTitle("Choose filament");
  await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button", { name: /Use this match/ })).toBeNull();
  await user.click(button("Cancel"));
  expect(article("01").getAttribute("data-kind")).toBe("matched");
});

test("an unmatched line offers its invoice suggestions, can defer a match, or be excluded", async () => {
  const { user } = await openReview();
  await user.click(inLine("02", "Choose filament"));
  await user.click(button("PLA Matte · Ocean Blue Use this match"));
  expect(article("02").getAttribute("data-kind")).toBe("matched");
  await user.click(inLine("02", "Change match"));
  await user.click(button("Choose later"));
  expect(article("02").getAttribute("data-kind")).toBe("unmatched");
  await user.click(inLine("02", "Change line kind"));
  await user.click(button("Not filament"));
  expect(article("02").getAttribute("data-kind")).toBe("not_filament");
  expect(summary()).toEqual(["4 spools", "USD 72.00"]);
});

test("pack and quantity edits do not apply until Done, and invalid totals prevent Done", async () => {
  const { user } = await openReview();
  await user.click(inLine("01", "Edit count"));
  const quantity = screen.getByRole<HTMLInputElement>("spinbutton", { name: "Quantity" });
  fireEvent.input(quantity, { target: { value: "5000" } });
  await waitFor(() => expect(button("Done").disabled).toBe(true));
  fireEvent.input(quantity, { target: { value: "3" } });
  await waitFor(() => expect(button("Done").disabled).toBe(false));
  await user.click(button("Cancel"));
  expect(summary()).toEqual(["5 spools", "USD 96.00"]);
  await user.click(inLine("01", "Edit count"));
  await user.click(button("Increase Quantity"));
  await user.click(button("Done"));
  expect(summary()).toEqual(["7 spools", "USD 96.00"]);
});

test("a review with nothing to import can include a line previously marked not filament", async () => {
  const { user } = await openReview({ [REVIEW]: { body: { ...review, lines: [nozzle], spools: 0, total: 0 } } });
  expect(button("Choose arrival").disabled).toBe(true);
  await user.click(inLine("01", "Change line kind"));
  await user.click(button("Treat as filament"));
  expect(article("01").getAttribute("data-kind")).toBe("unmatched");
  expect(button("Choose arrival").disabled).toBe(false);
  expect(summary()).toEqual(["2 spools", "USD 24.00"]);
});

test("bundle colors belong to individual rolls and reducing the count cannot restore a removed choice", async () => {
  const { user } = await openReview({ [REVIEW]: { body: { ...review, lines: [bundle] } } });
  await user.click(inLine("01", /^Spool 6:/));
  await user.click(button("Prusa Orange"));
  expect(inLine("01", "Spool 6: Prusa Orange. Choose a color").disabled).toBe(false);
  await user.click(inLine("01", "Change count"));
  await user.click(button("Decrease Spools"));
  await user.click(button("Save count"));
  expect(within(article("01")).queryByRole("button", { name: /^Spool 6:/ })).toBeNull();
  await user.click(inLine("01", "Change count"));
  await user.click(button("Increase Spools"));
  await user.click(button("Save count"));
  expect(inLine("01", "Spool 6: To be chosen. Choose a color").disabled).toBe(false);
});

test("only one bundle opens and an entered count can be cleared from a count-less bundle", async () => {
  const { user } = await openReview({ [REVIEW]: { body: { ...review, lines: [starter, starter, unmatched] } } });
  await user.click(inLine("02", /Bundle/));
  expect(within(article("01")).queryByRole("button", { name: "Enter count" })).toBeNull();
  await user.click(inLine("02", "Enter count"));
  await pageTitle("How many spools?");
  expect(button("Save count").disabled).toBe(true);
  await user.click(button("Increase Spools"));
  await user.click(button("Save count"));
  expect(summary()[0]).toBe("2 spools");
  await user.click(inLine("02", "Change count"));
  await user.click(button("Clear count"));
  expect(summary()[0]).toBe("1 spool");
});
