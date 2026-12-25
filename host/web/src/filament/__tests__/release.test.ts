import { afterEach, expect, test } from "bun:test";
import type { ElementPublication } from "@prism3d/shared/elements";
import { runtimeFor } from "@prism3d/shared/runtime";
import { fakeApi, resetFakeApi } from "../../../../../shared/web/__tests__/fake-api";
import type { SettingsContext } from "../../../../../shared/web/src/settings";
import { releaseManifestId } from "../../release-manifest";
import { mountFilamentRelease } from "../release";

const member = { role: "member", profile: "ada", version: 0, printer_ids: null } as const;
const disposals: (() => void)[] = [];
const permissions = "/api/session/permissions";
const ingress = "/api/hassio_ingress/fixture";
const afterRead = () => new Promise<void>((done) => setImmediate(done));

afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  resetFakeApi();
});

type Screen = HTMLElement & { active: boolean; settingsContext: SettingsContext | undefined };

function construct(page: Document, tag: string): Screen {
  return Object.assign(page.createElement(tag), { active: false, settingsContext: undefined });
}

function entry(path: string, installed = true, insideIngress = false) {
  if (insideIngress) {
    document.documentElement.dataset["filamentHost"] = "home-assistant";
    document.documentElement.dataset["ingressPath"] = ingress;
    window.history.replaceState(null, "", ingress + path);
  } else window.history.replaceState(null, "", path);
  const page = document.implementation.createHTMLDocument();
  const declaration = page.createElement("script");
  declaration.type = "application/json";
  declaration.id = releaseManifestId;
  declaration.textContent = JSON.stringify({
    apps: [
      {
        id: "filament",
        apiBase: "/api/filament/",
        sidebar: [{ path: "/filament", label: "Filament" }],
        settingsSections: [],
        elements: installed
          ? [{ tag: "filament-inventory", module: "@prism3d/filament/inventory", stylesheet: "/test.css" }]
          : [],
      },
      {
        id: "help",
        apiBase: "/api/help/",
        sidebar: [{ path: "/help", label: "Help" }],
        settingsSections: [],
        elements: [{ tag: "help-page", module: "@prism3d/help/page", stylesheet: "/help.css" }],
      },
      {
        id: "settings",
        apiBase: "/api/settings/",
        sidebar: [{ path: "/settings", label: "Settings" }],
        settingsSections: [],
        elements: [{ tag: "settings-page", module: "@prism3d/settings/page", stylesheet: "/settings.css" }],
      },
    ],
  });
  page.head.append(declaration);
  const root = page.createElement("div");
  page.body.append(root);
  return { page, root };
}

function open(path: string, options: { installed?: boolean; standalone?: boolean; ingress?: boolean } = {}) {
  const { page, root } = entry(path, options.installed, options.ingress);
  const admission = `GET ${options.ingress ? ingress : ""}${permissions}`;
  const api = fakeApi({ [admission]: { body: member } });
  const publications: ElementPublication[] = [];
  const dispose = mountFilamentRelease(root, options.standalone ?? true, async (publication) => {
    publications.push(publication);
    return construct(page, publication.tag);
  });
  disposals.push(dispose);
  return { page, root, api, admission, publications, dispose };
}

test.each([false, true])("standalone Help bookmarks select Help, not inventory (ingress: %s)", async (ingress) => {
  const { root } = open("/help/filament/places#holders", { ingress });
  await afterRead();
  expect(root.querySelector("main help-page")?.isConnected).toBe(true);
  expect(root.querySelector("prism3d-frame")?.current).toBe("Help");
  expect(root.querySelector("filament-inventory")).toBeNull();
});

test("standalone settings receives the verified context without opening inventory", async () => {
  const { page, root, publications, dispose } = open("/settings?category=filament#clients");
  expect(root.querySelector('[role="status"]')?.textContent).toBe("Checking workshop access…");
  await afterRead();
  const shown = root.querySelector<Screen>("settings-page");
  expect(shown?.settingsContext?.session?.access).toEqual(member);
  expect(shown?.settingsContext?.standaloneFilament).toBe(true);
  expect(publications.map(({ tag }) => tag)).toEqual(["settings-page"]);
  dispose();
  expect(root.childElementCount).toBe(0);
  expect(runtimeFor(page).session).toBeNull();
});

test("a local permissions outage hides a still-mounted editor and restores that visit only on retry", async () => {
  const { root, api, admission, publications } = open("/filament/spools/K7Q2M", { standalone: false });
  await afterRead();
  const screen = root.querySelector<Screen>("filament-inventory");
  expect(screen?.active).toBe(true);
  api.route(admission, { status: 503 });
  window.dispatchEvent(new Event("focus"));
  await afterRead();
  expect(root.querySelector('[role="alert"]')).not.toBeNull();
  expect(screen?.parentElement?.hidden).toBe(true);
  expect(screen?.active).toBe(false);
  api.route(admission, { body: member });
  root.querySelector<HTMLButtonElement>('[role="alert"] button')?.click();
  await afterRead();
  expect(root.querySelector("filament-inventory")).toBe(screen);
  expect(screen?.active).toBe(true);
  expect(screen?.parentElement?.hidden).toBe(false);
  expect(publications.map(({ tag }) => tag)).toEqual(["filament-inventory"]);
});

test("ingress verification loss removes the active inventory and a verified retry starts a new visit", async () => {
  const { root, api, admission, publications } = open("/filament/spools", { ingress: true });
  await afterRead();
  const prior = root.querySelector("filament-inventory");
  expect(prior?.tagName).toBe("FILAMENT-INVENTORY");
  api.route(admission, { status: 503 });
  window.dispatchEvent(new Event("focus"));
  await afterRead();
  expect(prior?.isConnected).toBe(false);
  expect(root.querySelector("filament-inventory")).toBeNull();
  api.route(admission, { body: member });
  root.querySelector<HTMLButtonElement>('[role="alert"] button')?.click();
  await afterRead();
  expect(root.querySelector("filament-inventory")).not.toBe(prior);
  expect(publications.map(({ tag }) => tag)).toEqual(["filament-inventory", "filament-inventory"]);
  expect(api.navigations()).toEqual([]);
});

test("the installed app stays in the frame when its inventory publication is unavailable", async () => {
  const { root, publications } = open("/filament/catalog", { installed: false });
  await afterRead();
  expect(root.querySelector("filament-inventory")).toBeNull();
  expect(root.querySelector('[role="alert"]')).toBeInstanceOf(HTMLElement);
  expect(root.querySelector("prism3d-frame")?.current).toBe("Filament");
  expect(publications).toEqual([]);
});
