import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import type {
  InstalledSettingsOwner,
  SectionContext,
  SettingsContext,
  SettingsContribution,
} from "../../../../../../../shared/web/src/settings";
import { readSettingsAddress } from "../address";
import { observeColumns, pack } from "../columns";
import { element } from "../page";

const printers = {
  id: "printers",
  settingsSections: ["printers-settings", "printers-streaming-overlays", "printers-connected-account"],
};
const filament = { id: "filament", settingsSections: ["filament-settings"] };
const projects = { id: "projects", settingsSections: ["projects-settings", "projects-connected-account"] };
const admin: Session = { epoch: 0, access: { role: "admin", profile: "ada", version: 0 } };
const member: Session = { epoch: 0, access: { role: "member", profile: "grace", version: 0, printer_ids: [] } };
const guest: Session = { epoch: 0, access: { role: "guest" } };
const prefix = "/api/hassio_ingress/local-test";
const placed: Array<{ owner: string; tag: string; element: DraftSection }> = [];
let failedTag: string | undefined;

class DraftSection extends HTMLElement implements SettingsContribution {
  settings: SectionContext | undefined;

  connectedCallback() {
    const label = this.ownerDocument.createElement("label");
    label.textContent = "Example owner draft";
    label.append(this.ownerDocument.createElement("input"));
    this.append(label);
  }
}

customElements.define("test-settings-section", DraftSection);
customElements.define("settings-page", element);
const runtime = new BrowserRuntime({
  installed: [
    { id: "host", apiBase: "/api/" },
    { id: "help", apiBase: "/api/help/" },
    {
      id: "printers",
      apiBase: "/api/printers/",
      help: {
        label: "Printers",
        index: "/printers/help/index.json",
        ids: ["printers.overlay-source", "printers.overlay-browser-source"],
        settingsHelp: {
          "overlay-source": "printers.overlay-source",
          "overlay-browser-source": "printers.overlay-browser-source",
        },
      },
    },
    ...[filament, projects].map(({ id }) => ({ id, apiBase: `/api/${id}/` })),
  ],
  fetch: async (path) => {
    if (path === "/api/projects/storage/admin") {
      return Response.json({ roots: ["approved"], can_add_s3: false, locations: [], policies: [] });
    }
    if (path === "/api/settings/release-updates")
      return Response.json({ enabled: false, installed: null, result: null });
    return new Response(null, { status: 404 });
  },
  placeElement: async (owner, tag) => {
    if (tag === failedTag) throw new Error("Section module unavailable");
    const element = new DraftSection();
    placed.push({ owner, tag, element });
    return element;
  },
});

function open(path: string, installed: readonly InstalledSettingsOwner[], fields: Partial<SettingsContext> = {}) {
  window.history.replaceState(null, "", path);
  const page = new element();
  page.runtime = runtime;
  page.settingsContext = {
    session: admin,
    installed,
    standaloneFilament: false,
    ingressPath: "",
    climate: false,
    invoiceAi: true,
    ...fields,
  };
  runtime.setSession(page.settingsContext.session);
  document.body.append(page);
  return page;
}

function tabs() {
  return within(screen.getByRole("navigation", { name: "Settings categories" }));
}

function labels() {
  return tabs()
    .getAllByRole("link")
    .map((link) => link.textContent);
}

afterEach(() => {
  document.body.replaceChildren();
  window.history.replaceState(null, "", "/");
  placed.length = 0;
  failedTag = undefined;
  runtime.setSession(null);
  localStorage.clear();
  delete document.documentElement.dataset["appearance"];
  delete document.documentElement.dataset["colorScheme"];
});

test("the current Settings visit places one Help panel and only explicit Learn more changes its page", async () => {
  open("/settings", [filament]);
  const appearance = within(await screen.findByRole("region", { name: "Appearance" }));
  const control = appearance.getAllByRole("button", { name: "Learn more" })[0];
  if (!control) throw new Error("Missing card help");
  fireEvent.click(control);
  await screen.findByRole("textbox", { name: "Example owner draft" });
  const placedPanel = placed.find(({ tag }) => tag === "help-panel");
  expect(placedPanel?.owner).toBe("help");
  const panel = placedPanel?.element;
  if (!panel) throw new Error("No panel");
  expect(panel.getAttribute("entry")).toBe("settings.appearance");
  const signIn = within(screen.getByRole("region", { name: "Sign-in" }));
  const next = signIn.getByRole("button", { name: "Learn more" });
  next.focus();
  expect(panel.getAttribute("entry")).toBe("settings.appearance");
  fireEvent.click(next);
  expect(panel.getAttribute("entry")).toBe("settings.sign-in");
  fireEvent.click(tabs().getByRole("link", { name: "Filament" }));
  await screen.findByRole("link", { name: "Filament", current: "page" });
  expect(panel.isConnected).toBe(true);
  expect(panel.getAttribute("entry")).toBe("settings.sign-in");
  panel.dispatchEvent(new CustomEvent("close-help", { bubbles: true }));
  await waitFor(() => expect(panel.isConnected).toBe(false));
});

test.each([
  { name: "People", card: "people", session: admin },
  { name: "My devices", card: "people", session: member },
  { name: "Home Assistant", card: "home-assistant", session: admin },
  { name: "AI providers", card: "ai-providers", session: member },
  { name: "Connected accounts", card: "connected-accounts", session: member },
  { name: "Release updates", card: "release-updates", session: admin },
])("$name opens its own help and receives focus on return from Help", async ({ name, card, session }) => {
  open(`/settings#${card}`, [printers, filament], { climate: true, session });
  const region = await screen.findByRole("region", { name });
  await waitFor(() => expect(document.activeElement === region).toBe(true));
  fireEvent.click(within(region).getByRole("button", { name: "Learn more" }));
  await waitFor(() => {
    const panel = placed.find(({ tag }) => tag === "help-panel");
    expect(panel?.element.getAttribute("entry")).toBe(`settings.${card}`);
  });
});

test("a failed panel placement leaves its card usable and a later placement can succeed", async () => {
  failedTag = "help-panel";
  open("/settings", [], { session: member });
  const appearance = within(await screen.findByRole("region", { name: "Appearance" }));
  const control = appearance.getAllByRole("button", { name: "Learn more" })[0];
  if (!control) throw new Error("Missing control");
  fireEvent.click(control);
  fireEvent.click(await screen.findByRole("button", { name: "Close help" }));
  expect(document.activeElement).toBe(control);
  failedTag = undefined;
  fireEvent.click(control);
  await screen.findByRole("textbox", { name: "Example owner draft" });
  expect(placed.map(({ tag }) => tag)).toEqual(["help-panel"]);
});

test("only an installed owner's card declaration can select its category from Help", () => {
  const installed = [
    {
      id: "projects",
      apiBase: "/api/projects/",
      help: {
        label: "Library",
        index: "/library/help/index.json",
        ids: ["projects.example"],
        settingsHelp: { example: "projects.example", detail: "projects.example#section" },
      },
    },
  ];
  const url = new URL("https://example.test/settings#example");
  expect(readSettingsAddress(url, installed)).toEqual({ category: "projects", target: "example", overlays: false });
  expect(readSettingsAddress(url, [])).toEqual({ category: "general", target: undefined, overlays: false });
  url.hash = "detail";
  expect(readSettingsAddress(url, installed)).toEqual({ category: "general", target: undefined, overlays: false });
  url.hash = "appearance";
  expect(readSettingsAddress(url, installed)).toEqual({ category: "general", target: "appearance", overlays: false });
});

test("an overlay bookmark selects the builder or link recovery, never a previously issued URL", () => {
  const installed = runtime.installed;
  const url = new URL("https://example.test/settings#overlay-source");
  expect(readSettingsAddress(url, installed)).toEqual({
    category: "printers",
    target: "overlay-source",
    overlays: true,
  });
  url.hash = "overlay-browser-source";
  expect(readSettingsAddress(url, installed)).toEqual({
    category: "printers",
    target: "overlay-tokens",
    overlays: true,
  });
});

test("bundled labels match approved categories and open a Projects bookmark as Library", async () => {
  open("/settings?category=projects", [printers, filament, projects]);
  await screen.findByRole("navigation", { name: "Settings categories" });
  expect(labels()).toEqual(["General", "Printers", "Filament", "Library", "Storage"]);
  expect(tabs().getByRole("link", { name: "Library", current: "page" }).getAttribute("href")).toBe(
    "/settings?category=projects",
  );
  await screen.findByRole("textbox", { name: "Example owner draft" });
  expect(placed.map(({ tag }) => tag).sort()).toEqual(["projects-connected-account", "projects-settings"]);
});

test("standalone Projects does not place or label absent owners even with a Filament bookmark", async () => {
  open("/settings?category=filament", [projects], { invoiceAi: false });
  await screen.findByRole("heading", { name: "Appearance" });
  expect(labels()).toEqual(["General", "Library", "Storage"]);
  expect(tabs().getByRole("link", { name: "General", current: "page" })).toBeTruthy();
  expect(placed.every(({ owner }) => owner === "projects")).toBe(true);
  expect(screen.queryByText("Filament settings are not available here.")).toBeNull();
});

test("Storage bookmark selects its own pane without placing Library, including a Member return", async () => {
  open("/settings#storage", [projects], { session: member, invoiceAi: false });
  const region = await screen.findByRole("region", { name: "Storage" });
  expect(tabs().getByRole("link", { name: "Storage", current: "page" }).getAttribute("href")).toBe(
    "/settings?category=storage",
  );
  await waitFor(() => expect(document.activeElement?.id).toBe("storage"));
  expect(within(region).getByRole("status").dataset["state"]).toBe("member");
  expect(placed).toEqual([]);
});

test("standalone Projects retains a storage draft across category navigation but not a session replacement", async () => {
  const page = open("/settings?category=storage", [projects], { invoiceAi: false });
  fireEvent.click(await screen.findByRole("button", { name: "Add destination" }));
  fireEvent.click(await screen.findByRole("button", { name: "Approved mount" }));
  const name = await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" });
  fireEvent.input(name, { target: { value: "My mount" } });
  fireEvent.click(tabs().getByRole("link", { name: "Library" }));
  await screen.findByRole("link", { name: "Library", current: "page" });
  expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
  fireEvent.click(tabs().getByRole("link", { name: "Storage" }));
  const restored = await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" });
  expect(restored.value).toBe("My mount");
  if (!page.settingsContext) throw new Error("Expected a Settings context");
  runtime.setSession(member);
  page.settingsContext = { ...page.settingsContext, session: member };
  await screen.findByRole("region", { name: "Storage" });
  expect(name.isConnected).toBe(false);
});

test("ingress Member uses prefixed links and has no local identity actions", async () => {
  open(`${prefix}/settings?category=filament`, [filament], {
    session: member,
    ingressPath: prefix,
    standaloneFilament: true,
    climate: true,
  });
  await screen.findByRole("textbox", { name: "Example owner draft" });
  expect(labels()).toEqual(["General", "Filament", "Storage"]);
  expect(
    tabs()
      .getAllByRole("link")
      .map((link) => link.getAttribute("href")),
  ).toEqual([`${prefix}/settings`, `${prefix}/settings?category=filament`, `${prefix}/settings?category=storage`]);
  expect(screen.queryByRole("button", { name: "Sign out" })).toBeNull();
  expect(placed[0]?.element.settings?.policy).toBe("required");
});

test.each(["filament", "printers", "storage"])(
  "a Guest never receives private Settings placements at %s",
  async (category) => {
    open(`/settings?category=${category}`, [printers, filament, projects], { session: guest });
    expect((await screen.findByRole("status")).textContent?.trim().length).toBeGreaterThan(0);
    expect(screen.queryByRole("button")).toBeNull();
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(placed).toEqual([]);
  },
);

test("a member can return to General when no Printers preference cards are available", async () => {
  open("/settings?category=printers", [printers], { session: member });
  const section = await screen.findByRole("textbox", { name: "Example owner draft" });
  const memberContribution = placed.find(({ tag }) => tag === "printers-settings")?.element;
  if (!memberContribution?.settings) throw new Error("Missing member's Printers contribution");
  memberContribution.settings.reportAvailable(false);
  await waitFor(() => expect(tabs().queryByRole("link", { name: "Printers" }) === null).toBe(true));
  expect(tabs().getByRole("link", { name: "General", current: "page" }).getAttribute("href")).toBe("/settings");
  expect(section.closest("[hidden]") !== null).toBe(true);
});

test.each(["/settings?category=printers&view=overlays", "/settings#overlay-source"])(
  "a Member cannot open the Admin overlays view at %s",
  async (url) => {
    open(url, [printers], { session: member });
    await screen.findByRole("textbox", { name: "Example owner draft" });
    expect(placed.map(({ tag }) => tag)).toEqual(["printers-settings"]);
  },
);

test("an Admin opens the overlays publication without loading the Printers Settings cards", async () => {
  open("/settings?category=printers&view=overlays", [printers, filament, projects]);
  await screen.findByRole("textbox", { name: "Example owner draft" });
  expect(placed.map(({ tag }) => tag)).toEqual(["printers-streaming-overlays"]);
  expect(screen.queryByRole("navigation", { name: "Settings categories" })).toBeNull();
});

test("a Member without invoice reading has no empty Filament category", async () => {
  open("/settings?category=filament", [filament], { session: member, invoiceAi: false });
  await screen.findByRole("heading", { name: "Appearance" });
  expect(labels()).toEqual(["General", "Storage"]);
  expect(placed).toEqual([]);
});

test("a failed installed module does not hide the rest of Settings", async () => {
  failedTag = "filament-settings";
  open("/settings?category=filament", [filament]);
  const notice = await screen.findByText("These settings could not load. Reload the page to try again.");
  expect(notice.getAttribute("role")).toBe("alert");
  expect(tabs().getByRole("link", { name: "Filament", current: "page" })).toBeTruthy();
  fireEvent.click(tabs().getByRole("link", { name: "General" }));
  await screen.findByRole("heading", { name: "Appearance" });
  expect(notice.closest("[hidden]")).toBeTruthy();
});

test("unavailable Library sections restore focus to General without removing the owner", async () => {
  open("/settings?category=projects", [projects]);
  await screen.findByRole("textbox", { name: "Example owner draft" });
  const library = tabs().getByRole("link", { name: "Library", current: "page" });
  library.focus();
  const main = placed.find(({ tag }) => tag === "projects-settings");
  const account = placed.find(({ tag }) => tag === "projects-connected-account");
  if (!main?.element.settings || !account?.element.settings) throw new Error("Missing installed Projects placement");
  main.element.settings.reportAvailable(false);
  account.element.settings.reportAvailable(false);
  await screen.findByText("Library settings are not available here.");
  expect(tabs().queryByRole("link", { name: "Library" })).toBeNull();
  await waitFor(() =>
    expect(document.activeElement === tabs().getByRole("link", { name: "General", current: "page" })).toBe(true),
  );
  expect(window.location.search).toBe("?category=projects");
});

test("category history retains an editor, while a replacement session discards it", async () => {
  const page = open("/settings?category=filament", [filament]);
  const draft = await screen.findByRole<HTMLInputElement>("textbox", { name: "Example owner draft" });
  fireEvent.input(draft, { target: { value: "unsaved" } });
  fireEvent.click(tabs().getByRole("link", { name: "General" }));
  await screen.findByRole("heading", { name: "Appearance" });
  expect(draft.isConnected).toBe(true);
  expect(screen.queryByRole("textbox", { name: "Example owner draft" })).toBeNull();

  window.history.back();
  await waitFor(() =>
    expect(document.activeElement === tabs().getByRole("link", { name: "Filament", current: "page" })).toBe(true),
  );
  expect(screen.getByRole("textbox", { name: "Example owner draft" })).toBe(draft);
  expect(draft.value).toBe("unsaved");

  page.settingsContext = {
    session: member,
    installed: [filament],
    ingressPath: "",
    standaloneFilament: true,
    climate: false,
    invoiceAi: true,
  };
  runtime.setSession(member);
  await waitFor(() => expect(draft.isConnected).toBe(false));
  const replacement = await screen.findByRole<HTMLInputElement>("textbox", { name: "Example owner draft" });
  expect(replacement.value).toBe("");
});

test("an account return is captured once and the address is reduced to its bookmark", async () => {
  open("/settings?category=projects&community=connected#community-accounts", [projects]);
  await screen.findByRole("textbox", { name: "Example owner draft" });
  expect(placed[0]?.element.settings?.returnUrl.searchParams.get("community")).toBe("connected");
  expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
  expect(document.activeElement).toBe(screen.getByRole("region", { name: "Connected accounts" }));
});

test("a Printers-only release clears the private account visit when leaving the document", async () => {
  open("/settings?prusa=connected", [printers], { invoiceAi: false });
  const card = within(await screen.findByRole("region", { name: "Connected accounts" }));
  const oldEditor = await card.findByRole("textbox", { name: "Example owner draft" });
  expect(card.getByText("Your profile")).toBeTruthy();
  expect(card.queryByText("Public search and manual imports work without an account.")).toBeNull();
  expect(screen.getAllByRole("region", { name: "Connected accounts" })).toHaveLength(1);
  expect(placed.map(({ tag }) => tag)).toEqual(["printers-connected-account"]);
  expect(placed[0]?.element.settings?.returnUrl.searchParams.get("prusa")).toBe("connected");
  window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true }));
  await waitFor(() => expect(oldEditor.isConnected).toBe(false));
  window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
  await screen.findByRole("textbox", { name: "Example owner draft" });
  expect(placed.at(-1)?.element.settings?.returnUrl.searchParams.has("prusa")).toBe(false);
});

test("a permission refresh preserves the same visit but a changed grant replaces it", async () => {
  const context: SettingsContext = {
    session: member,
    installed: [filament],
    ingressPath: "",
    standaloneFilament: true,
    climate: false,
    invoiceAi: true,
  };
  const page = open("/settings?category=filament", [filament], context);
  const preserved = await screen.findByRole("textbox", { name: "Example owner draft" });
  page.settingsContext = { ...context };
  await page.updateComplete;
  expect(preserved.isConnected).toBe(true);
  const changed: Session = { ...member, access: { role: "member", profile: "grace", version: 0, printer_ids: ["p1"] } };
  page.settingsContext = { ...context, session: changed };
  runtime.setSession(changed);
  await page.updateComplete;
  expect(preserved.isConnected).toBe(false);
  await screen.findByRole("textbox", { name: "Example owner draft" });
});

test("a standalone Admin's unread sign-in policy stays unknown to Filament", async () => {
  open("/settings?category=filament", [filament], { standaloneFilament: true });
  await screen.findByRole("textbox", { name: "Example owner draft" });
  await waitFor(() => expect(placed[0]?.element.settings?.policy).toBe("unavailable"));
});

test("Appearance is a browser preference with a labelled radio group", async () => {
  open("/settings", [], { invoiceAi: false });
  const panel = within(await screen.findByRole("region", { name: "Appearance" }));
  expect(panel.getByText("This browser")).toBeTruthy();
  const picker = within(panel.getByRole("radiogroup", { name: "Theme" }));
  expect(picker.getByRole("radio", { name: "System", checked: true })).toBeTruthy();
  fireEvent.click(picker.getByRole("radio", { name: "Dark" }));
  expect(await picker.findByRole("radio", { name: "Dark", checked: true })).toBeTruthy();
  expect(localStorage.getItem("prism3d.appearance")).toBe("dark");
  expect(document.documentElement.dataset["colorScheme"]).toBe("dark");
});

test("the current tab can still change Appearance when browser storage is blocked", async () => {
  const storage = Object.getOwnPropertyDescriptor(window, "localStorage");
  if (!storage) throw new Error("No storage on the test window");
  Object.defineProperty(window, "localStorage", {
    get() {
      throw new DOMException("Storage is blocked", "SecurityError");
    },
  });
  try {
    open("/settings", [], { invoiceAi: false });
    fireEvent.click(await screen.findByRole("radio", { name: "Dark" }));
    expect(await screen.findByRole("radio", { name: "Dark", checked: true })).toBeTruthy();
    expect(document.documentElement.dataset["colorScheme"]).toBe("dark");
  } finally {
    Object.defineProperty(window, "localStorage", storage);
  }
});

test("packs cards by shortest column without reordering them", () => {
  expect(pack([300, 120, 100, 250], 2, 16)).toEqual([
    { column: 0, top: 0 },
    { column: 1, top: 0 },
    { column: 1, top: 136 },
    { column: 1, top: 252 },
  ]);
});

function measuredCard(height: number) {
  const node = document.createElement("section");
  const size = () => (node.hidden ? 0 : height);
  Object.defineProperty(node, "offsetHeight", { get: size });
  node.getBoundingClientRect = () => new DOMRect(0, 0, 300, size());
  return node;
}

class Measurements implements ResizeObserver {
  readonly observing = new Set<Element>();

  constructor(private readonly changed: ResizeObserverCallback) {}

  observe(node: Element) {
    this.observing.add(node);
  }

  unobserve(node: Element) {
    this.observing.delete(node);
  }

  disconnect() {
    this.observing.clear();
  }

  resize(target: Element) {
    const entry: ResizeObserverEntry = {
      target,
      contentRect: target.getBoundingClientRect(),
      borderBoxSize: [],
      contentBoxSize: [],
      devicePixelContentBoxSize: [],
    };
    this.changed([entry], this);
  }
}

test("wide Settings pack visible cards; a phone and a removed card restore normal flow", async () => {
  const root = document.createElement("div");
  const grid = document.createElement("div");
  grid.className = "settings-page-columns";
  grid.style.setProperty("--columns", "2");
  grid.style.columnGap = "20px";
  root.append(grid);
  const first = measuredCard(280);
  const second = measuredCard(100);
  const third = measuredCard(150);
  const hidden = measuredCard(180);
  hidden.hidden = true;
  grid.append(first, second, third, hidden);
  document.body.append(root);
  let observer: Measurements | undefined;
  const Original = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class extends Measurements {
    constructor(changed: ResizeObserverCallback) {
      super(changed);
      observer = this;
    }
  };
  const stop = observeColumns(root);
  globalThis.ResizeObserver = Original;
  try {
    if (!observer) throw new Error("Expected Settings to observe its card grid");
    observer.resize(grid);
    expect(grid.hasAttribute("data-packed")).toBe(true);
    expect(first.style.gridColumn).toBe("1");
    expect(second.style.gridColumn).toBe("2");
    expect(third.style.gridColumn).toBe("2");
    expect(third.style.gridRow).toBe("121 / span 150");
    expect(hidden.style.gridRow).toBe("");
    expect([...grid.children]).toEqual([first, second, third, hidden]);

    grid.style.setProperty("--columns", "1");
    observer.resize(grid);
    expect(grid.hasAttribute("data-packed")).toBe(false);
    expect(third.style.gridRow).toBe("");
    expect(third.style.gridColumn).toBe("");

    third.remove();
    await waitFor(() => expect(observer?.observing.has(third)).toBe(false));
  } finally {
    stop();
    root.remove();
  }
  expect(observer?.observing.size).toBe(0);
});
