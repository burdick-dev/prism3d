import type { Page, Route } from "@playwright/test";
import type { Access } from "../../../web/src/access";
import type { FleetLayout } from "../../../web/src/workshop/data/fleet-preference";
import type { Printer, PrinterModel } from "../../../web/src/workshop/data/printers";

export const scope = "67156da3-620e-499c-889b-8359d95ddd16";
export const listPath = "**/api/printers";
export const displayPath = "**/api/printers/display-preference";
export const controlsPath = "**/api/printers/*/controls";
export const snapmaker: PrinterModel = {
  id: "snapmaker-u1",
  name: "Snapmaker U1",
  description: "Four-tool printer",
  protocol: "moonraker",
  drawing: "toolchanger",
};

export function printer(id: string, name: string, overrides: Partial<Printer> = {}): Printer {
  return {
    id,
    name,
    address: "printer.example",
    model: snapmaker,
    status: "connected",
    job_state: "standby",
    job_name: null,
    job_progress: null,
    nozzle_temp: null,
    bed_temp: 60,
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    light_on: null,
    has_token: false,
    slots: null,
    toolheads: [],
    ...overrides,
  };
}

type Options = {
  models?: readonly PrinterModel[];
  access?: Access;
  layout?: FleetLayout;
  liveFeeds?: "all" | "limited" | "paused";
};

/** Stub only HTTP boundaries. Each test owns the listings and can replace an endpoint to drive changes. */
export async function workshopApi(
  page: Page,
  printers: () => readonly Printer[],
  {
    models = [snapmaker],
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
  return page.getByRole("article").filter({ has: page.getByRole("heading", { name, exact: true }) });
}
