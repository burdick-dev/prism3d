import { expect, test } from "@playwright/test";
import type { Library } from "../../../apps/printers/web/src/elements/timelapses/library";
import type { PrusaPrinter } from "../../../apps/printers/web/src/fleet-data/prusa-fleet";
import { checkComponent, verifyBudget } from "../figma/check";
import { compare, components } from "../figma/compare";
import { checkControls, pointerStates } from "../figma/controls";
import { measure } from "../figma/measure";
import { cards, openFleet } from "./figma-fleet";
import { card, printer, workshopApi } from "./workshop-fixture";

const widths = { phone: 390, tablet: 820, desktop: 1280, wide: 1920 };

// Compact uses the same fleet grid with the details collapsed. Also check the
// separate Compact masters: the desktop sample has two 12px wider tracks.
for (const [layout, view, samples] of [
  ["fleet", "cards", widths],
  ["fleet", "compact", { phone: widths.phone, desktop: widths.desktop }],
  ["compact", "compact", { phone: widths.phone, desktop: widths.desktop + 24 }],
] as const) {
  for (const [size, width] of Object.entries(samples)) {
    test(`${size} ${layout} master matches each printer in ${view} view`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      await openFleet(page, view);
      const expanded = view === "cards";
      const usage = expanded ? "printers-card" : "printers-card:collapsed";
      for (const { printer, state } of cards) {
        const root = card(page, printer.name);
        const disclosure = `${expanded ? "Hide" : "Show"} details, ${printer.name}`;
        await expect(root.getByRole("button", { name: disclosure, expanded })).toBeVisible();
        await expect(root.getByRole("region", { name: "Job" })).toHaveAttribute("data-state", state);
        const variant = `layout=${layout}, size=${size}, printer=${printer.id}`;
        await checkComponent(page, usage, "Printer card", variant, {
          root,
          name: root.getByRole("heading", { name: printer.name, exact: true }),
          model: root.getByTitle(printer.model.name, { exact: true }),
        });
      }
    });
  }
}

test("Core's finished job uses the primary action for Plate cleared", async ({ page }) => {
  await openFleet(page);
  const action = card(page, "Core").getByRole("button", { name: "Plate cleared" });
  await expect(action).toHaveCSS("height", "40px");
  await checkControls(page, "printers-job", { primary: action });
});

for (const [size, width, cardWidth] of [
  ["large", widths.desktop, 480],
  ["small", widths.phone, 358],
] as const) {
  test(`${size} reading tiles distinguish the active nozzle from the bed`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await openFleet(page);
    // Only expanded cards render readings. Compact has no summary tiles to measure.
    for (const { printer, name, active } of [
      { printer: "Core", name: "Bed", active: false },
      { printer: "Atlas", name: "Right", active: true },
    ]) {
      const owner = card(page, printer);
      await expect(owner).toBeVisible();
      expect(await owner.evaluate((node) => Math.round(node.getBoundingClientRect().width))).toBe(cardWidth);
      const temperatures = owner.getByRole("region", { name: "Temperatures" });
      const root = temperatures.getByRole("button", { name });
      const variant = `kind=detail, size=${size}, active=${active}`;
      await checkComponent(page, "printers-readings", "Reading tile", variant, {
        root,
        label: root.getByTitle(name, { exact: true }),
        value: root.getByRole("strong"),
        caption: root.getByTitle(/°$/),
        ...(active ? { dot: root.locator('[aria-hidden="true"]') } : {}),
      });
      const caption = root.getByTitle(/°$/);
      expect(await caption.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    }
  });
}

test("wide cards fill the reading row and distinguish steady and cooling active nozzles", async ({ page }) => {
  await page.setViewportSize({ width: widths.desktop, height: 900 });
  await workshopApi(page, () =>
    [220, 250].map((temperature) =>
      printer(`tool-${temperature}`, `Tool ${temperature}`, {
        toolheads: [
          { label: "Left", temperature: 35, target: 0, active: false },
          { label: "Right", temperature, target: 220, active: true },
        ],
        chamber_temp: 32,
      }),
    ),
  );
  await page.goto("/");
  for (const [name, color] of [
    ["Tool 220", "--muted"],
    ["Tool 250", "--thermal-cool"],
  ] as const) {
    const row = card(page, name).getByRole("region", { name: "Temperatures" });
    const nozzle = row.getByRole("button", { name: /^Right / });
    await expect(nozzle).toBeVisible();
    const caption = await measure(nozzle.getByTitle(/220°$/), "caption", "printers-readings");
    expect(caption?.color).toBe(color);
    const width = await row.evaluate((node) => node.getBoundingClientRect().width);
    const tile = await nozzle.evaluate((node) => node.getBoundingClientRect().width);
    expect(width).toBeGreaterThan(446);
    expect(tile * 4 + 3 * 8).toBeCloseTo(width, 0);
  }
});

test("the Wi-Fi reading uses the default status chip", async ({ page }) => {
  await openFleet(page);
  const root = card(page, "Atlas").getByRole("listitem", { name: "Wi-Fi signal" });
  await checkComponent(page, "printers-card", "Status chip", "state=default", {
    root,
    label: root.getByText("−58 dBm", { exact: true }),
  });
});

// All printers starts selected. Visit it last so each filter starts unselected.
const filters = [
  ["needs-attention", "Needs attention", 1],
  ["printing", "Printing", 2],
  ["idle", "Idle", 1],
  ["offline", "Offline", 1],
  ["all-printers", "All printers", 5],
] as const;

for (const [layout, width] of [
  ["tile", widths.desktop],
  ["pill", widths.phone],
] as const) {
  test(`each fleet status ${layout} shows its count before and after selection`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await openFleet(page);
    const region = page.getByRole("region", { name: "Fleet", exact: true });
    for (const [status, name, count] of filters) {
      const root = region.getByRole("button", { name: `${name}: ${count}`, exact: true });
      const label = layout === "pill" && status === "needs-attention" ? "Attention" : name;
      for (const selected of [false, true]) {
        if (selected) await root.click();
        await expect(root).toHaveAttribute("aria-pressed", String(selected));
        const text = root.getByText(label, { exact: true }).filter({ visible: true });
        await expect(text).toHaveCSS("font-weight", selected ? "700" : "400");
        const variant = `layout=${layout}, status=${status}, selected=${selected}`;
        await checkComponent(page, "printers-fleet", "Fleet status", variant, {
          root,
          label: text,
          value: root.getByRole("strong"),
          ...(status === "all-printers" ? {} : { dot: root.locator('[aria-hidden="true"]') }),
        });
      }
    }
  });
}

test("fleet search and visibility controls use the workshop styles", async ({ page }) => {
  await openFleet(page);
  // The toolbar keeps the search label separate from its input and Clear button.
  const search = page.getByRole("textbox", { name: "Find a printer" });
  await checkControls(page, "printers-fleet", {
    checkbox: page.getByRole("checkbox", { name: "Hide offline" }),
    field: search,
  });
  await search.fill("Atlas");
  expect(await measure(search, "value", "printers-fleet")).toMatchObject({ color: "--ink" });
  await page.getByRole("button", { name: "Clear search" }).click();
  await expect(search).toBeFocused();
  expect(await measure(search, "value", "printers-fleet")).toMatchObject({ color: "--muted" });
});

test("pressing the fleet checkbox label gives box feedback without hiding a printer", async ({ page }) => {
  await openFleet(page);
  const checkbox = page.getByRole("checkbox", { name: "Hide offline" });
  const label = page.getByText("Hide offline", { exact: true });
  const check = async (state: "hover" | "pressed" | "disabled") => {
    const box = components["Checkbox"]?.[`checked=false, state=${state}`]?.["box"];
    const facts = await measure(checkbox, "box", "printers-fleet");
    if (!box || !facts) throw new Error("Missing checkbox");
    expect(compare(box, facts)).toEqual([]);
  };
  await pointerStates(label, check);
  await checkbox.evaluate((node) => node.setAttribute("disabled", ""));
  await pointerStates(label, () => check("disabled"));
  await expect(checkbox).not.toBeChecked();
  await expect(card(page, "Studio")).toBeVisible();
});

test("the checkbox comparison rejects a hidden tick", async ({ page }) => {
  await openFleet(page);
  const checkbox = page.getByRole("checkbox", { name: "Hide offline" });
  await checkbox.check();
  const tick = () => measure(checkbox, "tick", "printers-fleet");
  expect(await tick()).toMatchObject({ stroke: "--on-accent" });

  await page.addStyleTag({ content: "label.checkbox > input:checked::after { display: none; }" });
  await expect(tick()).rejects.toThrow("Missing visible tick pseudo-element");
});

test("forced colors leave the fleet checkbox's appearance to Chromium", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await openFleet(page);
  const checkbox = page.getByRole("checkbox", { name: "Hide offline" });
  await expect(checkbox).toHaveCSS("appearance", "auto");
  await checkbox.press("Space");
  await expect(checkbox).toBeChecked();
  await checkbox.press("Space");
  await expect(checkbox).not.toBeChecked();
});

test("camera preferences use the shared toggle", async ({ page }) => {
  await workshopApi(page, () => []);
  await page.goto("/?element=printers-settings");
  // The fleet's light and plug switches are icon actions, not track switches.
  await checkControls(page, "printers-settings", {
    toggle: page.getByRole("switch", { name: "Show printers without a camera" }),
  });
});

test("local printer edits use the editor's action and field styles", async ({ page }) => {
  await openFleet(page);
  const core = card(page, "Core");
  await core.getByRole("button", { name: "Actions for Core" }).click();
  await core.getByRole("button", { name: "Edit printer" }).click();
  // Staging (not saving) a removal exposes the editor's plain text action beside its custom form controls.
  await page.getByRole("button", { name: "Forget the saved key" }).click();
  await checkControls(page, "printers-editor", {
    primary: page.getByRole("button", { name: "Save changes" }),
    secondary: page.getByRole("button", { name: "Cancel" }),
    text: page.getByRole("button", { name: "Keep it" }),
    field: page.getByRole("textbox", { name: "Printer name" }),
  });
});

test("Prusa Connect edit controls use the shared styles", async ({ page }) => {
  const personal: PrusaPrinter = {
    id: "5d21484d-2daf-45fb-a88b-b72f343bcd00",
    account_id: "08f850bd-74c3-468e-a955-d3b142100099",
    revision: "939e6577-9692-4189-a2bf-faad004badb8",
    name: "Office",
    connection: "Studio account",
    location: null,
    model: "XL",
    online: true,
    state: "IDLE",
    checked_at: "2026-12-20T12:00:00Z",
    cloud_snapshots: false,
    can_add_local: true,
  };
  await workshopApi(page, () => []);
  await page.route("**/api/printers/prusa-connect", (route) => route.fulfill({ json: { printers: [personal] } }));
  await page.route("**/api/printers/prusa-connect/poll", (route) => route.fulfill({ status: 204 }));
  await page.goto("/");
  const office = card(page, personal.name);
  await office.getByRole("button", { name: "Actions for Office" }).click();
  await office.getByRole("button", { name: "Edit printer" }).click();
  const dialog = page.getByRole("dialog", { name: "Edit printer" });
  const name = dialog.getByRole("textbox", { name: "Name" });
  await expect(name).toHaveCSS("width", "368px");
  // Chromium reserves 38px for the modal. Dialog and form insets/borders take another 92px.
  await page.setViewportSize({ width: 450, height: 900 });
  await expect(name).toHaveCSS("width", "320px");
  await checkControls(page, "printers-prusa", {
    primary: dialog.getByRole("button", { name: "Save changes" }),
    secondary: dialog.getByRole("button", { name: "Cancel" }),
    text: dialog.getByRole("button", { name: "Add local connection" }),
    field: name,
    checkbox: dialog.getByRole("checkbox", { name: "Prusa Connect snapshots" }),
  });
});

test("timelapse printer filters distinguish selected and unselected chips", async ({ page }) => {
  const library: Library = { printers: [{ id: "atlas", name: "Atlas", bambu: true, mode: "off" }], clips: [] };
  await workshopApi(page, () => []);
  await page.route("**/api/printers/timelapses", (route) => route.fulfill({ json: library }));
  await page.goto("/timelapses");
  await checkControls(page, "printers-timelapses:breadcrumb", {
    chip: [page.getByRole("link", { name: "Printers", exact: true })],
  });
  const filters = page.getByRole("group", { name: "Filter by printer" });
  await checkControls(page, "printers-timelapses", {
    chip: [
      filters.getByRole("button", { name: "Atlas", pressed: false }),
      filters.getByRole("button", { name: "All printers", pressed: true }),
    ],
  });
});

test("Printers agrees with the Figma difference budget", verifyBudget);
