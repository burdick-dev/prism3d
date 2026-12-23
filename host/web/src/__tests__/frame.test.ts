import { afterEach, expect, test } from "bun:test";
import { type ReleaseManifest, releaseManifestId } from "../release-manifest";
import "../frame/frame";

const filamentSettings: ReleaseManifest = {
  apps: [
    {
      id: "filament",
      apiBase: "/api/filament/",
      sidebar: [{ path: "/filament", label: "Filament" }],
      settingsSections: [],
      elements: [],
    },
    {
      id: "settings",
      apiBase: "/api/settings/",
      sidebar: [{ path: "/settings", label: "Settings" }],
      settingsSections: [],
      elements: [],
    },
  ],
};

function install(manifest: ReleaseManifest) {
  const script = document.createElement("script");
  script.type = "application/json";
  script.id = releaseManifestId;
  script.textContent = JSON.stringify(manifest);
  document.head.append(script);
}

function destinations(scope: ParentNode, navigation = "nav") {
  return [...scope.querySelectorAll(`${navigation} a`)].map((link) => link.getAttribute("href"));
}

function button(frame: ParentNode, name: string) {
  const control = frame.querySelector<HTMLButtonElement>(`button[aria-label="${name}"]`);
  if (!control) throw new Error(`Missing button: ${name}`);
  return control;
}

afterEach(() => {
  document.body.replaceChildren();
  document.getElementById(releaseManifestId)?.remove();
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
  localStorage.removeItem("prism3d.sidebar");
});

test("native frame keeps the route's light-DOM screen and hides destinations until a verified grant arrives", async () => {
  install(filamentSettings);
  const frame = document.createElement("prism3d-frame");
  frame.setAttribute("product", "filament");
  frame.setAttribute("current", "Filament");
  const main = document.createElement("main");
  const editor = document.createElement("input");
  editor.value = "Unsaved draft";
  main.append(editor);
  frame.append(main);
  document.body.append(frame);
  await frame.updateComplete;
  expect(frame.querySelector("nav")).toBeNull();
  expect(frame.querySelector("button[aria-label=Menu]")).toBeNull();
  expect(frame.textContent).toContain("Filament by Prism3D");
  frame.setAttribute("access-role", "member");
  await frame.updateComplete;
  expect(destinations(frame)).toEqual(["/filament"]);
  expect(destinations(frame, ".sidebar-footer")).toEqual(["https://github.com/burdick-dev/prism3d", "/settings"]);
  expect(frame.querySelector("nav [aria-current=page]")?.getAttribute("href")).toBe("/filament");
  expect(frame.lastElementChild).toBe(main);
  expect(main.firstElementChild).toBe(editor);
  expect(editor.value).toBe("Unsaved draft");
  expect(frame.shadowRoot).toBeNull();
});

test("ingress keeps links under the document prefix and never offers local Guest sign-in", async () => {
  install(filamentSettings);
  document.documentElement.dataset["filamentHost"] = "home-assistant";
  document.documentElement.dataset["ingressPath"] = "/api/hassio_ingress/test";
  const frame = document.createElement("prism3d-frame");
  frame.product = "filament";
  frame.current = "Settings";
  frame.accessRole = "member";
  document.body.append(frame);
  await frame.updateComplete;
  const menu = button(frame, "Menu");
  menu.click();
  await frame.updateComplete;
  expect(destinations(frame)).toEqual(["/api/hassio_ingress/test/filament", "/api/hassio_ingress/test/settings"]);
  expect(menu.getAttribute("aria-expanded")).toBe("true");
  frame.accessRole = null;
  await frame.updateComplete;
  expect(frame.querySelector("nav")).toBeNull();
  frame.accessRole = "guest";
  await frame.updateComplete;
  expect(button(frame, "Menu").getAttribute("aria-expanded")).toBe("false");
  expect(destinations(frame)).toEqual(["/api/hassio_ingress/test/filament"]);
  expect(frame.querySelector("a[aria-label=Settings]")).toBeNull();
});

test("reconnecting a frame closes an open menu without removing the route's content", async () => {
  install(filamentSettings);
  const frame = document.createElement("prism3d-frame");
  frame.current = "Filament";
  frame.accessRole = "member";
  document.body.append(frame);
  await frame.updateComplete;
  const main = document.createElement("main");
  frame.append(main);
  const menu = button(frame, "Menu");
  menu.click();
  await frame.updateComplete;
  expect(menu.getAttribute("aria-expanded")).toBe("true");
  frame.remove();
  document.body.append(frame);
  await frame.updateComplete;
  expect(menu.getAttribute("aria-expanded")).toBe("false");
  expect(frame.lastElementChild).toBe(main);
});

test("an absent document manifest never falls back to a list of protected destinations", async () => {
  const frame = document.createElement("prism3d-frame");
  frame.current = "Filament";
  frame.accessRole = "admin";
  document.body.append(frame);
  await frame.updateComplete;
  expect(destinations(frame)).toEqual([]);
  expect(frame.querySelector("a[aria-label=Settings]")).toBeNull();
});
