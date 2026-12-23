import { afterEach, expect, test } from "bun:test";
import { type BrowserRuntime, installRuntime, type Session } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { printerFixture } from "../../../fleet-data/__tests__/printer-fixture";
import { noDetails } from "../../../fleet-data/details";
import type { FleetPrinter } from "../../../fleet-data/fleet-printer";
import { element } from "../card";

const admin: Session = { epoch: 0, access: { role: "admin", profile: "fixture", version: 0 } };
const windows = new Map<HTMLIFrameElement, BrowserRuntime>();
afterEach(async () => {
  for (const [frame, runtime] of windows) {
    frame.contentDocument?.body.replaceChildren();
    runtime.setSession(null);
    await Promise.resolve();
    frame.remove();
  }
  windows.clear();
});

function card(printer?: FleetPrinter, session = admin) {
  const frame = document.createElement("iframe");
  const settings = Reflect.get(window, "happyDOM").settings;
  const enabled = settings.enableIframePageLoading;
  settings.enableIframePageLoading = true;
  try {
    document.body.append(frame);
  } finally {
    settings.enableIframePageLoading = enabled;
  }
  const page = frame.contentDocument;
  const browser = frame.contentWindow;
  if (!page || !browser) throw new Error("Missing card test document");
  const runtime = installRuntime(page, {
    installed: [{ id: "printers", apiBase: "/api/printers/" }],
    placeElement: async (_owner, tag) => page.createElement(tag),
    fetch: async () => Response.json([printerFixture()]),
    openChanges: () => Object.assign(new EventTarget(), { close() {} }),
  });
  windows.set(frame, runtime);
  runtime.setSession(session);
  browser.customElements.define("printers-card", element);
  const host = page.createElement("printers-card");
  if (!(host instanceof element)) throw new Error("Missing registered card");
  host.printer = printer;
  host.printerId = printer?.id ?? "atlas";
  page.body.append(host);
  return { host, screen: within(page.body), page, runtime };
}

test("a card can resolve its printer by ID without hosting the fleet or settings", async () => {
  const { host, screen } = card();
  const shown = within(await screen.findByRole("article", { name: "Atlas" }));
  expect(shown.getByRole("heading", { name: "Atlas" })).toBe(shown.getByRole("heading", { level: 2 }));
  expect(host.shadowRoot).toBeNull();
});

test("a collapsed card offers a labelled disclosure and keeps focus when toggling", async () => {
  const { host, screen } = card(printerFixture());
  const shown = await screen.findByRole("button", { name: "Hide details, Atlas" });
  let id: unknown;
  host.addEventListener("printers-card-disclosure", (event) => {
    if (event instanceof CustomEvent) id = event.detail.printerId;
    host.expanded = false;
  });
  shown.focus();
  fireEvent.click(shown);
  expect(id).toBe("atlas");
  const collapsed = await screen.findByRole("button", { name: "Show details, Atlas" });
  expect(collapsed.getAttribute("aria-expanded")).toBe("false");
  expect(collapsed).toBe(shown);
});

test("admin options expose the plate check and dispatch editing with the actual local ID", async () => {
  const { host, screen } = card(printerFixture());
  let request: unknown;
  host.addEventListener("printer-editor-open", (event) => {
    if (event instanceof CustomEvent) request = event.detail;
  });
  const options = await screen.findByRole("button", { name: "Actions for Atlas" });
  fireEvent.click(options);
  const check = await screen.findByRole("link", { name: "Plate check" });
  expect(check.getAttribute("href")).toBe("/plate-check/atlas");
  fireEvent.click(screen.getByRole("button", { name: "Edit printer" }));
  expect(request).toEqual({ mode: "edit", id: "atlas" });
  await waitFor(() => expect(options.getAttribute("aria-expanded")).toBe("false"));
});

test("guests see the door and Wi-Fi readings without an administrative menu", async () => {
  const { screen } = card(printerFixture({ details: { ...noDetails, wifi_dbm: -42, door_open: false } }), {
    epoch: 1,
    access: { role: "guest" },
  });
  const facts = within(await screen.findByRole("list", { name: "Printer facts" }));
  expect(facts.getByRole("listitem", { name: "Wi-Fi signal −42 dBm" }).getAttribute("aria-label")).toBe(
    "Wi-Fi signal −42 dBm",
  );
  expect(facts.getByRole("listitem", { name: "Door closed" }).getAttribute("aria-label")).toBe("Door closed");
  expect(screen.queryByRole("button", { name: "Actions for Atlas" })).toBeNull();
});
