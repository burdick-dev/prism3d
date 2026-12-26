import { expect, type Page, test } from "@playwright/test";
import { type ReleaseManifest, releaseManifestId } from "../../../host/web/src/release-manifest";
import { capture, fixedWorkshop } from "../../visual";
import { openSettings } from "./fixture";

fixedWorkshop();

const connection = {
  url: "https://ha.example",
  token_saved: true,
  revision: "fixture",
  status: { state: "connected", checked_at: "2026-01-02T14:58:00Z" },
};
const maker = {
  id: "fixture",
  name: "Maker",
  workshop_role: "admin",
  suspended: false,
  access_version: 1,
  printer_ids: null,
  sign_ins: [],
  passkeys: [{ id: "laptop", label: "Laptop", created_at: "2026-01-01T09:00:00Z", last_used_at: null }],
};
const anthropic = {
  id: "8f0c7c56-0f47-4c3a-9f61-3a3f7f4fd001",
  kind: "anthropic",
  address: null,
  confirmed_host: null,
  has_key: true,
  shared: false,
  updated_at: "2026-01-01T10:00:00Z",
};
const answers = {
  "/api/people": {
    you: maker.id,
    people: [maker, { ...maker, id: "member", name: "Rowan", workshop_role: "member", passkeys: [] }],
    invites: [{ id: "invite", created_at: "2026-01-01T09:00:00Z", expires_at: "2026-01-08T09:00:00Z" }],
  },
  "/api/printers": [{ id: "atlas", name: "Atlas" }],
  "/api/settings/release-updates": { enabled: true, installed: "2026.1.0", result: null },
  "/api/settings/home-assistant": connection,
  "/api/settings/home-assistant/power": {
    bindings: [
      {
        printer_id: "atlas",
        revision: "power",
        device_id: "plug",
        device_name: "Smart plug",
        entities: { power: "sensor.watts" },
      },
    ],
  },
  "/api/filament/place-climate": { bindings: [] },
  "/api/filament/places": { places: [] },
  "/api/filament/trusted-proxies": {
    proxies: [
      {
        id: "proxy",
        name: "Workshop proxy",
        network: "192.0.2.4",
        created_at: "2026-01-01T09:00:00Z",
        last_forwarded_at: null,
      },
    ],
    seen_from: "192.0.2.4",
  },
  "/api/filament/tailscale": { connection: null },
  "/api/ai/providers": { providers: [anthropic], keeps_keys: true },
};

/** The sensor and network cards read these apps' APIs. No peer element or settings section is published. */
async function installPeers(page: Page) {
  const peers = ["printers", "filament"].map((id) => ({
    id,
    apiBase: `/api/${id}/`,
    sidebar: [],
    elements: [],
    settingsSections: [],
  }));
  const script = new RegExp(`(<script[^>]*id="${releaseManifestId}"[^>]*>)([^<]*)`);
  await page.route(
    (url) => url.pathname === "/settings",
    async (route) => {
      const headers = { ...route.request().headers(), "sec-fetch-dest": "document" };
      const response = await route.fetch({ headers });
      const body = (await response.text()).replace(script, (_, tag: string, json: string) => {
        const { apps }: ReleaseManifest = JSON.parse(json);
        return tag + JSON.stringify({ apps: [...apps, ...peers] });
      });
      await route.fulfill({ response, body });
    },
  );
}

test("capture every General card an Admin sees", async ({ page }, info) => {
  for (const [path, json] of Object.entries(answers)) {
    await page.route(
      (url) => url.pathname === path,
      (route) => route.fulfill({ json }),
    );
  }
  await installPeers(page);
  const unexpected = await openSettings(page, "admin", "climate", "invoice-ai");
  const card = (name: string) => page.getByRole("region", { name, exact: true });
  const people = card("People");
  const assistant = card("Home Assistant");
  const providers = card("AI providers");
  const network = card("Network");
  await expect(people.getByRole("article", { name: "Rowan" })).toBeVisible();
  await expect(assistant.getByText("Smart plug")).toBeVisible();
  await expect(providers.getByRole("button", { name: /^Anthropic/ })).toBeVisible();
  await expect(network.getByRole("article", { name: "Workshop proxy" })).toBeVisible();

  const root = "apps/settings/web/src";
  const shared = [
    `${root}/elements/page/page.css`,
    "shared/web/document.css",
    "shared/web/settings-card.css",
    "shared/web/help-controls.css",
    "shared/web/links.css",
    "shared/web/chip.css",
    "shared/web/toggle.css",
  ];
  const section = (name: string, view: string, css: string) => [
    `${root}/sections/${name}/${view}`,
    `${root}/sections/${name}/${css}`,
    ...shared,
  ];
  const peopleSources = section("people", "rows.ts", "people.css");
  const assistantSources = section("home-assistant", "connection-view.ts", "home-assistant.css");
  const sensorSources = section("home-assistant", "sensor-rows.ts", "home-assistant.css");
  const providerSources = section("ai-providers", "section.ts", "ai-providers.css");
  const networkSources = section("network", "proxy-view.ts", "network.css");
  const general = [`${root}/elements/page/general.ts`, ...shared];
  await capture(page, info, "settings", {
    categories: { locator: page.getByRole("navigation", { name: "Settings categories" }), sources: general },
    "sign-in-card": { locator: page.locator("#sign-in"), sources: section("sign-in", "sign-in.ts", "sign-in.css") },
    "sign-in-toggle": { locator: page.getByRole("switch", { name: "Require sign-in" }), sources: shared },
    "appearance-card": { locator: card("Appearance"), sources: general },
    "theme-picker": { locator: page.getByRole("radiogroup", { name: "Theme" }), sources: general },
    "people-card": { locator: people, sources: peopleSources },
    "person-row": { locator: people.getByRole("article", { name: "Rowan" }), sources: peopleSources },
    "home-assistant-card": { locator: assistant, sources: assistantSources },
    "edit-connection": {
      locator: assistant.getByRole("button", { name: "Edit connection" }),
      sources: assistantSources,
    },
    "sensor-row": { locator: assistant.getByRole("listitem"), sources: sensorSources },
    "ai-providers-card": { locator: providers, sources: providerSources },
    "ai-provider": { locator: providers.getByRole("button", { name: /^Anthropic/ }), sources: providerSources },
    "network-card": { locator: network, sources: networkSources },
    "address-seen": { locator: network.getByText("192.0.2.4", { exact: true }).first(), sources: networkSources },
    "release-updates-card": {
      locator: card("Release updates"),
      sources: section("release-updates", "view.ts", "release-updates.css"),
    },
  });
  expect(unexpected).toEqual([]);
});
