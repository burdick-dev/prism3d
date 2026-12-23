import type { Page, Route } from "@playwright/test";
import type { Printer, PrinterModel } from "../../../apps/printers/web/src/fleet-data/printers";
import type { CameraPreferences, FleetLayout } from "../../../apps/printers/web/src/settings/preferences";
import type { Access } from "../../../shared/web/src/runtime";
import { printerFixture, snapmakerU1 } from "../../printer-fixture";

export const scope = "67156da3-620e-499c-889b-8359d95ddd16";
export const listPath = "**/api/printers";
export const displayPath = "**/api/printers/display-preference";
export const controlsPath = "**/api/printers/*/controls";
export { snapmakerU1 as snapmaker };

type PrinterOverrides = Omit<Parameters<typeof printerFixture>[0], "id" | "name" | "model"> & {
  model?: PrinterModel;
};

export function printer(id: Printer["id"], name: string, overrides: PrinterOverrides = {}): Printer {
  return printerFixture({
    id,
    name,
    model: snapmakerU1,
    status: "connected",
    job_state: "standby",
    bed_temp: 60,
    ...overrides,
  });
}

type Options = {
  models?: readonly PrinterModel[];
  access?: Access;
  layout?: FleetLayout;
  liveFeeds?: CameraPreferences["liveFeeds"];
};

/** Stub only HTTP boundaries. Each test owns the listings and can replace an endpoint to drive changes. */
export async function workshopApi(
  page: Page,
  printers: () => readonly Printer[],
  {
    models = [snapmakerU1],
    access = { role: "admin", profile: scope, version: 1 },
    layout = "cards",
    liveFeeds = "all",
  }: Options = {},
) {
  await page.route("**/api/**", (route) => route.fulfill({ status: 404 }));
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: access }));
  await page.route(listPath, (route) => get(route, printers()));
  await page.route("**/api/printer-models", (route) => get(route, models));
  await page.route(displayPath, (route) => get(route, { default_view: layout, profile_scope: scope }));
  await page.route("**/api/printers/camera-preferences", (route) =>
    get(route, {
      profile_scope: scope,
      live_feeds: liveFeeds,
      max_fps: 0,
      max_live_feeds: 1,
      snapshot_interval_seconds: 5,
      show_without_camera: true,
    }),
  );
  // A 204 stops EventSource from reconnecting when a scenario has no live changes.
  await page.route("**/api/printers/events", (route) => route.fulfill({ status: 204 }));
}

function get(route: Route, json: unknown) {
  return route.request().method() === "GET" ? route.fulfill({ json }) : route.fallback();
}

export function card(page: Page, name: string) {
  return page.getByRole("article", { name, exact: true });
}
