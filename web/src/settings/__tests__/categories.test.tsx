import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, waitForElementToBeRemoved, within } from "../../__tests__/as-admin";
import { settings, settingsPath, storageSettingsPath as storagePath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";
import { connectionPath, homeAssistantApi } from "./home-assistant-fixtures";

function open(path = "/settings") {
  const api = homeAssistantApi();
  api.route("GET /api/filament/clients", { status: 403 });
  api.route(`GET ${settingsPath}`, { body: settings });
  api.route("GET /api/ai/providers", { body: { providers: [], keeps_keys: true } });
  api.route("GET /api/ai/models/invoice", { body: { preferred: null, backup: null } });
  window.history.replaceState(null, "", path);
  render(<Settings />);
  return { api, user: userEvent.setup() };
}

function categories() {
  return within(screen.getByRole("navigation", { name: "Settings categories" }));
}

test("opens General by default and offers only available Settings categories", async () => {
  open();
  const links = categories();
  await waitForElementToBeRemoved(links.getByRole("link", { name: "Printers" }));
  expect(links.getByRole("link", { name: "General", current: "page" })).toBeTruthy();
  expect(links.getAllByRole("link").map((link) => link.textContent)).toEqual(["General", "Filament", "Library"]);
  expect(await screen.findByRole("heading", { name: "Home Assistant" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Filament API clients" })).toBeNull();
});

test("opens Library from an existing Projects bookmark without exposing other categories' controls", async () => {
  open("/settings?category=projects");
  expect(categories().getByRole("link", { name: "Library", current: "page" }).getAttribute("href")).toBe(
    "/settings?category=projects",
  );
  expect(await screen.findByRole("heading", { name: "Search providers" })).toBeTruthy();
  expect(screen.queryByRole("switch", { name: "Require sign-in" })).toBeNull();
});

test("switches categories without saving or discarding a General settings draft", async () => {
  const { api, user } = open();
  const url = "https://example.invalid";
  await user.type(await screen.findByRole("textbox", { name: "Home Assistant URL" }), url);
  await user.click(categories().getByRole("link", { name: "Filament" }));
  expect(window.location.search).toBe("?category=filament");
  expect(await screen.findByRole("heading", { name: "Filament API clients" })).toBeTruthy();
  expect(screen.queryByRole("textbox", { name: "Home Assistant URL" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Register a client" })).toBeNull();

  await user.click(categories().getByRole("link", { name: "General" }));
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Home Assistant URL" }).value).toBe(url);
  expect(api.sent("PUT", connectionPath)).toHaveLength(0);
});

test("Back returns to the preceding category and restores focus to its link", async () => {
  const { user } = open();
  const nav = categories();
  await user.click(nav.getByRole("link", { name: "Filament" }));
  const general = nav.getByRole("link", { name: "General" });
  await act(async () => {
    const restored = new Promise((resolve) => window.addEventListener("popstate", resolve, { once: true }));
    window.history.back();
    await restored;
  });
  expect(nav.getByRole("link", { name: "General", current: "page" })).toBe(general);
  expect(document.activeElement).toBe(general);
});

test("an expired session returns to the selected Settings category after sign-in", async () => {
  const api = homeAssistantApi();
  api.route("GET /api/filament/clients", { status: 401 });
  window.history.replaceState(null, "", "/settings?category=filament");
  render(<Settings />);
  await waitFor(() => expect(api.navigations()).toContain("/login?next=%2Fsettings%3Fcategory%3Dfilament"));
});

test("an unavailable category doesn't leave Settings blank or redirect an anonymous visitor", async () => {
  const api = homeAssistantApi();
  api.route(`GET ${settingsPath}`, { status: 401 });
  window.history.replaceState(null, "", "/settings?category=projects");
  render(<Settings />);
  expect(await screen.findByText("Library settings are not available here.")).toBeTruthy();
  expect(categories().queryByRole("link", { name: "Library" })).toBeNull();
  expect(categories().getByRole("link", { name: "General", current: "page" })).toBeTruthy();
  expect(categories().queryByRole("link", { name: "Filament" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  expect(api.navigations()).toEqual([]);
});

test("returns focus to General when the focused Library category disappears", async () => {
  const api = homeAssistantApi();
  let finish = () => {};
  const pending = new Promise<{ status: number }>((resolve) => {
    finish = () => resolve({ status: 503 });
  });
  api.route(`GET ${settingsPath}`, () => pending);
  api.route(`GET ${storagePath}`, () => pending);
  window.history.replaceState(null, "", "/settings");
  render(<Settings />);
  const library = categories().getByRole("link", { name: "Library" });
  library.focus();
  await userEvent.setup().keyboard("{Enter}");
  expect(document.activeElement).toBe(library);
  finish();
  await screen.findByText("Library settings are not available here.");
  const general = categories().getByRole("link", { name: "General", current: "page" });
  // The notice renders before the effect that restores keyboard focus.
  await waitFor(() => expect(document.activeElement === general).toBe(true));
});

test("Filament holds the invoice model card, whose link to General changes the category in place", async () => {
  const { user } = open("/settings?category=filament");
  const card = within(await screen.findByRole("region", { name: "Invoice reading" }));
  expect(card.getByRole("heading", { name: "Model for reading invoices" })).toBeTruthy();
  await user.click(await card.findByRole("link", { name: "Connect a provider" }));
  expect(window.location.search).toBe("");
  expect(categories().getByRole("link", { name: "General", current: "page" })).toBeTruthy();
  expect(await screen.findByRole("heading", { name: "Home Assistant" })).toBeTruthy();
});
