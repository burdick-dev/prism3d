import { expect, type Page, test } from "@playwright/test";
import type { SettingsRoute } from "../../../shared/web/src/settings";
import { verifyBudget } from "../figma/check";
import { checkControls } from "../figma/controls";
import { openSettings } from "./fixture";

// Printer grants and the two sensor types depend on release membership. Supply
// only that public route input; no peer app or contributed section is mounted.
async function includeOwners(page: Page, ...owners: ("printers" | "filament")[]) {
  await page.route("**/api/printers", (route) => route.fulfill({ json: [] }));
  await page.evaluate((ids) => {
    const route = document.querySelector<SettingsRoute>("settings-page");
    if (!route?.settingsContext) throw new Error("Settings route is not ready");
    const context = route.settingsContext;
    route.settingsContext = {
      ...context,
      installed: [...context.installed, ...ids.map((id) => ({ id, settingsSections: [] }))],
    };
  }, owners);
}

test("measuring the sign-in and release switches leaves policy and consent unchanged", async ({ page }) => {
  await page.route("**/api/settings/release-updates", (route) =>
    route.request().method() === "GET"
      ? route.fulfill({ json: { enabled: false, installed: "2026.1.0", result: null } })
      : route.fallback(),
  );
  const unexpected = await openSettings(page, "admin");
  const policy = page.getByRole("switch", { name: "Require sign-in" });
  await checkControls(page, "settings-sign-in", { toggle: policy });
  await expect(policy).toBeChecked();
  const releases = page.getByRole("region", { name: "Release updates" });
  const toggle = releases.getByRole("switch", { name: "Check for new releases" });
  await expect(toggle).toBeEnabled();
  await checkControls(page, "settings-release-updates", { toggle });
  await expect(toggle).not.toBeChecked();
  await expect(releases.getByRole("button", { name: "Turn on" })).toHaveCount(0);
  expect(unexpected).toEqual([]);
});

test("member access matches the Figma actions and checkbox", async ({ page }) => {
  const member = {
    id: "member",
    name: "Rowan",
    workshop_role: "member",
    suspended: false,
    access_version: 1,
    printer_ids: null,
    sign_ins: [],
    passkeys: [],
  };
  await page.route("**/api/people", (route) =>
    route.fulfill({ json: { you: "fixture", people: [member], invites: [] } }),
  );
  await openSettings(page, "admin");
  await includeOwners(page, "printers");
  await page.getByRole("button", { name: "Change access for Rowan" }).click();
  // The grant editor pairs plain shared buttons with a native all-printers checkbox.
  const access = page.getByRole("group", { name: "Access for Rowan" });
  await checkControls(page, "settings-people", {
    primary: access.getByRole("button", { name: "Save access" }),
    secondary: access.getByRole("button", { name: "Cancel" }),
    checkbox: access.getByRole("checkbox", { name: "All local printers, including future printers" }),
  });
});

const connection = {
  url: "https://ha.example",
  token_saved: true,
  revision: "fixture",
  status: { state: "connected" },
};

test("the saved Home Assistant editor matches the Figma field, text action and Help chip", async ({ page }) => {
  await page.route("**/api/settings/home-assistant", (route) => route.fulfill({ json: connection }));
  await openSettings(page, "admin", "climate");
  await page.getByRole("button", { name: "Edit connection" }).click();
  await checkControls(page, "settings-home-assistant", {
    field: page.getByRole("textbox", { name: "Home Assistant URL" }),
    text: page.getByRole("button", { name: "Replace token" }),
    chip: [page.getByRole("region", { name: "Home Assistant" }).getByRole("button", { name: "Learn more" })],
  });
});

test("the sensor picker matches both Figma chip selections", async ({ page }) => {
  await page.route("**/api/settings/home-assistant", (route) => route.fulfill({ json: connection }));
  await page.route("**/api/settings/home-assistant/power", (route) => route.fulfill({ json: { bindings: [] } }));
  await page.route("**/api/settings/home-assistant/devices", (route) =>
    route.fulfill({ json: { source: connection.url, source_id: "fixture", devices: [] } }),
  );
  await openSettings(page, "admin", "climate");
  await includeOwners(page, "printers", "filament");
  await page.getByRole("button", { name: "Add sensor" }).click();
  await expect(page.getByRole("searchbox", { name: "Search devices" })).toBeVisible();
  // The dialog opens with power selected.
  const types = page.getByRole("group", { name: "Sensor type" });
  await checkControls(page, "settings-ha-sensors", {
    chip: [
      types.getByRole("button", { name: "Place sensor", pressed: false }),
      types.getByRole("button", { name: "Power meter / smart plug", pressed: true }),
    ],
  });
});

test("Settings agrees with the Figma difference budget", verifyBudget);
