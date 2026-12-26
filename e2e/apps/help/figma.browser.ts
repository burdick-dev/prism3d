import { expect, test } from "@playwright/test";
import { verifyBudget } from "../figma/check";
import { compare, components } from "../figma/compare";
import { checkControls, pointerStates } from "../figma/controls";
import { measure } from "../figma/measure";

test.beforeEach(async ({ page }) => {
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
});

test("pressing a populated search field keeps its focus ring and query", async ({ page }) => {
  await page.goto("/help");
  const search = page.getByRole("searchbox", { name: "Search help" });
  await search.fill("printer");
  const ring = components["Field"]?.["state=focus"]?.["focus"];
  if (!ring) throw new Error("Missing Field focus ring");
  await pointerStates(search, async () => {
    const facts = await measure(search, "focus", "help-library");
    if (!facts) throw new Error("Missing search field");
    expect(compare(ring, facts)).toEqual([]);
    expect(facts.color).toBe("--ink");
  });
  await expect(search).toHaveValue("printer");
});

test("Help search and index retry match the Figma field and secondary action", async ({ page }) => {
  await page.route("**/help/index.json", (route) => route.fulfill({ status: 503 }));
  await page.goto("/help");
  // Search has an accessible name but no visible label in the sidebar.
  const search = page.getByRole("searchbox", { name: "Search help" });
  await checkControls(page, "help-library", {
    field: search,
    secondary: page.getByRole("region", { name: "General" }).getByRole("button", { name: "Try again" }),
  });
  await search.fill("printer");
  expect(await measure(search, "value", "help-library")).toMatchObject({ color: "--ink" });
  await search.clear();
  expect(await measure(search, "value", "help-library")).toMatchObject({ color: "--muted" });
});

test("Help article retry matches the Figma primary action", async ({ page }) => {
  // Fail only the article: its retry uses the shared button without the library override.
  await page.route("**/help/help.workshop/index.html", (route) => route.fulfill({ status: 503 }));
  await page.goto("/help/help/workshop");
  await checkControls(page, "help-article-view", {
    primary: page.getByRole("button", { name: "Try again" }),
  });
});

test("Help article jumps match the unselected Figma Chip", async ({ page }) => {
  await page.goto("/help/help/upgrades");
  const jump = page.getByRole("article").getByRole("link", { name: "verify your data and access" });
  await checkControls(page, "help-article-view", { chip: [jump] });
});

test("equal-valued colors and type shorthands do not stand in for one another", async ({ page }) => {
  await page.route("**/help/index.json", (route) => route.fulfill({ status: 503 }));
  await page.goto("/help");
  const control = page.getByRole("searchbox", { name: "Search help" });
  // Make body and body-strong identical before probing, like the two shipped reds.
  await control.evaluate((node) => {
    document.documentElement.style.setProperty("--type-body-strong", "var(--type-body)");
    if (!(node instanceof HTMLElement)) throw new Error("Expected the search field");
    node.style.color = "var(--status-failed)";
    node.style.font = "var(--type-body-strong)";
  });
  const facts = await measure(control, "label", "help-library");
  if (!facts) throw new Error("Missing field");
  expect(compare({ fill: "danger", text: "Body" }, facts)).toEqual([
    { property: "color", design: "--danger", actual: "--status-failed" },
    { property: "text", design: "--type-body", actual: "--type-body-strong" },
  ]);
  expect(compare({ fill: "status/failed", text: "Body strong" }, facts)).toEqual([]);
  await control.evaluate((node) => {
    if (node instanceof HTMLElement) node.style.fontStyle = "italic";
  });
  const override = await measure(control, "label", "help-library");
  if (!override) throw new Error("Missing field");
  expect(compare({ fill: "status/failed", text: "Body strong" }, override).map(({ property }) => property)).toEqual([
    "text",
  ]);
});

test("Help agrees with the Figma difference budget", verifyBudget);
