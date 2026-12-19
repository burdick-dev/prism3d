// Add a spool (#361, Figma 729:200): with nothing chosen yet, it asks whether to start from an
// invoice or from the catalog.
import { expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { openImport } from "./import-fixtures";

test("My spools' Add a spool asks how to start", async () => {
  const user = userEvent.setup();
  openImport("/filament/spools?q=jade");

  const add = await screen.findByRole("link", { name: "Add a spool" });
  // My spools has no invoice button of its own: Add a spool offers it.
  expect(screen.queryByRole("link", { name: /invoice/i })).toBeNull();
  await user.click(add);

  expect(await screen.findByRole("heading", { level: 1, name: "Add a spool" })).toBeTruthy();
  expect(window.location.pathname + window.location.search).toBe("/filament/spools/new");
  const start = screen.getByRole("region", { name: "How would you like to start?" });
  const invoice = within(start).getByRole("link", { name: /^Add from invoice/ });
  expect(invoice.getAttribute("href")).toBe("/filament/invoice");
  expect(invoice.textContent).toContain("PDF, receipt image or order email · Review every line");
  expect(
    within(start)
      .getByRole("link", { name: /^Choose from catalog/ })
      .getAttribute("href"),
  ).toBe("/filament/catalog");
  const aside = screen.getByRole("complementary", { name: "Add now or when it arrives" });
  expect(
    within(aside).getByText(
      "Import a purchase when you order or after delivery. You decide whether it counts as stock.",
    ),
  ).toBeTruthy();

  await user.click(within(start).getByRole("link", { name: "Back to My spools" }));
  expect(window.location.pathname + window.location.search).toBe("/filament/spools?q=jade");
});

test("Choose from catalog opens the catalog", async () => {
  const user = userEvent.setup();
  openImport("/filament/spools/new");

  await user.click(await screen.findByRole("link", { name: /^Choose from catalog/ }));

  expect(window.location.pathname).toBe("/filament/catalog");
});
