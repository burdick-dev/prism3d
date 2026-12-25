import { afterEach, expect, spyOn, test } from "bun:test";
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
      id: "help",
      apiBase: "/api/help/",
      sidebar: [{ path: "/help", label: "Help" }],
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
  document.defaultView?.localStorage.removeItem("prism3d.sidebar");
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
  expect(frame.querySelector("a[aria-label=Help]")).toBeNull();
  expect(frame.querySelector("button[aria-label=Menu]")).toBeNull();
  expect(frame.querySelector('[data-product="filament"]')).toBeTruthy();
  frame.setAttribute("access-role", "member");
  await frame.updateComplete;
  expect(destinations(frame)).toEqual(["/filament"]);
  expect(destinations(frame, ".sidebar-footer")).toEqual([
    "/help",
    "https://github.com/burdick-dev/prism3d",
    "/settings",
  ]);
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
  expect(destinations(frame)).toEqual([
    "/api/hassio_ingress/test/filament",
    "/api/hassio_ingress/test/settings",
    "/api/hassio_ingress/test/help",
  ]);
  expect(menu.getAttribute("aria-expanded")).toBe("true");
  frame.accessRole = null;
  await frame.updateComplete;
  expect(frame.querySelector("nav")).toBeNull();
  frame.accessRole = "guest";
  await frame.updateComplete;
  expect(button(frame, "Menu").getAttribute("aria-expanded")).toBe("false");
  expect(destinations(frame)).toEqual(["/api/hassio_ingress/test/filament"]);
  expect(frame.querySelector("a[aria-label=Settings]")).toBeNull();
  expect(frame.querySelector("a[aria-label=Help]")?.getAttribute("href")).toBe("/api/hassio_ingress/test/help");
});

test("switching to desktop moves focus off the disappearing phone Help link", async () => {
  const dom: unknown = Reflect.get(window, "happyDOM");
  if (!dom || typeof dom !== "object" || !("setViewport" in dom) || typeof dom.setViewport !== "function")
    throw new Error("Expected Happy DOM viewport controls");
  const width = window.innerWidth;
  try {
    dom.setViewport({ width: 390 });
    install(filamentSettings);
    const frame = document.createElement("prism3d-frame");
    frame.current = "Help";
    frame.accessRole = "guest";
    document.body.append(frame);
    await frame.updateComplete;
    const menu = button(frame, "Menu");
    menu.click();
    await frame.updateComplete;
    const help = frame.querySelector<HTMLAnchorElement>('nav a[aria-label="Help"]');
    if (!help) throw new Error("Missing phone Help link");
    help.focus();
    expect(help.getAttribute("aria-current")).toBe("page");
    dom.setViewport({ width: 768 });
    await frame.updateComplete;
    expect(menu.getAttribute("aria-expanded")).toBe("true");
    dom.setViewport({ width: 1280 });
    await frame.updateComplete;
    expect(menu.getAttribute("aria-expanded")).toBe("false");
    expect(help.isConnected).toBe(false);
    expect(document.activeElement).toBe(button(frame, "Collapse sidebar"));
  } finally {
    dom.setViewport({ width });
  }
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
  expect(frame.querySelector("a[aria-label=Help]")).toBeNull();
  expect(frame.querySelector("a[aria-label=Settings]")).toBeNull();
});

test("the current rail can still be collapsed when storage denies reads and writes", async () => {
  const view = document.defaultView;
  if (!view) throw new Error("No browser window");
  const original = Object.getOwnPropertyDescriptor(view, "localStorage");
  Object.defineProperty(view, "localStorage", {
    configurable: true,
    get() {
      throw new DOMException("Storage denied", "SecurityError");
    },
  });
  try {
    const frame = document.createElement("prism3d-frame");
    document.body.append(frame);
    await frame.updateComplete;
    button(frame, "Collapse sidebar").click();
    await frame.updateComplete;
    expect(button(frame, "Expand sidebar")).toBeTruthy();
    frame.remove();

    const reloaded = document.createElement("prism3d-frame");
    document.body.append(reloaded);
    await reloaded.updateComplete;
    expect(button(reloaded, "Collapse sidebar")).toBeTruthy();
  } finally {
    if (original) Object.defineProperty(view, "localStorage", original);
    else Reflect.deleteProperty(view, "localStorage");
  }
});

test("a rail tooltip follows its scrolling link, does not open on touch, and dismisses on pointer down", async () => {
  install(filamentSettings);
  const frame = document.createElement("prism3d-frame");
  frame.current = "Filament";
  frame.accessRole = "member";
  document.body.append(frame);
  await frame.updateComplete;
  button(frame, "Collapse sidebar").click();
  await frame.updateComplete;

  const scroller = frame.querySelector<HTMLElement>(".sidebar-middle");
  const link = frame.querySelector<HTMLAnchorElement>("nav a[aria-label=Filament]");
  if (!scroller || !link) throw new Error("The rail did not render");
  const tooltip = () => frame.querySelector("[role=tooltip]");

  link.dispatchEvent(new PointerEvent("pointerenter", { pointerType: "touch" }));
  await frame.updateComplete;
  expect(tooltip()).toBeNull();
  link.dispatchEvent(new PointerEvent("pointerenter", { pointerType: "mouse" }));
  await frame.updateComplete;
  expect(tooltip()).toBeTruthy();
  scroller.scrollTop = 50;
  scroller.dispatchEvent(new Event("scroll"));
  expect(scroller.style.getPropertyValue("--sidebar-scroll-offset")).toBe("50px");

  link.dispatchEvent(new PointerEvent("pointerdown", { pointerType: "mouse" }));
  await frame.updateComplete;
  expect(tooltip()).toBeNull();
});

test("keyboard focus opens a rail tooltip that Escape and pointer down can dismiss without moving focus", async () => {
  install(filamentSettings);
  document.defaultView?.localStorage.setItem("prism3d.sidebar", "collapsed");
  const frame = document.createElement("prism3d-frame");
  frame.current = "Filament";
  frame.accessRole = "member";
  document.body.append(frame);
  await frame.updateComplete;
  expect(button(frame, "Expand sidebar")).toBeTruthy();
  const link = frame.querySelector<HTMLAnchorElement>("nav a[aria-label=Filament]");
  if (!link) throw new Error("Missing Filament link");
  // Happy DOM doesn't infer focus-visible from input modality; Chromium exercises that in navigation.spec.
  const matches = link.matches.bind(link);
  spyOn(link, "matches").mockImplementation((selector) => selector === ":focus-visible" || matches(selector));
  const tooltip = () => frame.querySelector("[role=tooltip]");
  link.focus();
  await frame.updateComplete;
  expect(tooltip()).toBeTruthy();
  link.blur();
  await frame.updateComplete;
  expect(tooltip()).toBeNull();
  link.focus();
  await frame.updateComplete;
  link.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await frame.updateComplete;
  expect(tooltip()).toBeNull();
  expect(document.activeElement).toBe(link);
  link.blur();
  link.focus();
  await frame.updateComplete;
  link.dispatchEvent(new PointerEvent("pointerdown", { pointerType: "mouse" }));
  await frame.updateComplete;
  expect(tooltip()).toBeNull();
  expect(document.activeElement).toBe(link);
});

test("leaving the last phone link closes the menu without moving focus back to Menu", async () => {
  install(filamentSettings);
  const frame = document.createElement("prism3d-frame");
  frame.current = "Filament";
  frame.accessRole = "member";
  const action = document.createElement("button");
  document.body.append(frame, action);
  await frame.updateComplete;
  const menu = button(frame, "Menu");
  menu.click();
  await frame.updateComplete;
  const help = frame.querySelector<HTMLAnchorElement>('nav a[aria-label="Help"]');
  if (!help) throw new Error("Missing phone Help link");
  help.focus();
  action.focus();
  await frame.updateComplete;
  expect(menu.getAttribute("aria-expanded")).toBe("false");
  expect(document.activeElement).toBe(action);
});

test("the phone menu leaves focus on a control that already had it when the menu opened", async () => {
  const frame = document.createElement("prism3d-frame");
  frame.current = "Filament";
  frame.accessRole = "member";
  const action = document.createElement("button");
  document.body.append(frame, action);
  await frame.updateComplete;
  action.focus();
  const menu = button(frame, "Menu");
  menu.click();
  await frame.updateComplete;
  expect(menu.getAttribute("aria-expanded")).toBe("true");
  action.click();
  await frame.updateComplete;
  expect(menu.getAttribute("aria-expanded")).toBe("false");
  expect(document.activeElement).toBe(action);
});
