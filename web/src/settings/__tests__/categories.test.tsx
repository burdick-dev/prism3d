import { expect, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { settings, settingsPath, storagePath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";
import { connectionPath, homeAssistantApi } from "./home-assistant-fixtures";

function open(path = "/settings") {
  const api = homeAssistantApi();
  api.route("GET /api/filament/clients", { status: 403 });
  api.route(`GET ${settingsPath}`, { body: settings });
  window.history.replaceState(null, "", path);
  render(<Settings />);
  return { api, user: userEvent.setup() };
}

function categories() {
  return within(screen.getByRole("navigation", { name: "Settings categories" }));
}

test("opens Workshop by default and offers only shipped Settings categories", async () => {
  open();
  const links = categories();
  expect(links.getByRole("link", { name: "Workshop", current: "page" })).toBeTruthy();
  expect(links.getByRole("link", { name: "Filament" })).toBeTruthy();
  expect(links.getByRole("link", { name: "Projects" })).toBeTruthy();
  expect(links.queryByRole("link", { name: "Printers" })).toBeNull();
  expect(await screen.findByRole("heading", { name: "Home Assistant" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Filament API clients" })).toBeNull();
});

test("opens a Projects link directly without exposing other categories' controls", async () => {
  open("/settings?category=projects");
  expect(categories().getByRole("link", { name: "Projects", current: "page" })).toBeTruthy();
  expect(await screen.findByRole("combobox", { name: "Provider" })).toBeTruthy();
  expect(screen.queryByRole("switch", { name: "Require sign-in" })).toBeNull();
});

test("switches categories without saving or discarding a Workshop draft", async () => {
  const { api, user } = open();
  await user.click(await screen.findByRole("button", { name: "Connect Home Assistant" }));
  const url = "https://example.invalid";
  await user.type(screen.getByRole("textbox", { name: "Home Assistant URL" }), url);
  await user.click(categories().getByRole("link", { name: "Filament" }));
  expect(window.location.search).toBe("?category=filament");
  expect(await screen.findByRole("heading", { name: "Filament API clients" })).toBeTruthy();
  expect(screen.queryByRole("textbox", { name: "Home Assistant URL" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Register a client" })).toBeNull();

  await user.click(categories().getByRole("link", { name: "Workshop" }));
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Home Assistant URL" }).value).toBe(url);
  expect(api.sent("PUT", connectionPath)).toHaveLength(0);
});

test("Back returns to the preceding category and restores focus to its link", async () => {
  const { user } = open();
  const nav = categories();
  await user.click(nav.getByRole("link", { name: "Filament" }));
  const workshop = nav.getByRole("link", { name: "Workshop" });
  await act(async () => {
    const restored = new Promise((resolve) => window.addEventListener("popstate", resolve, { once: true }));
    window.history.back();
    await restored;
  });
  expect(nav.getByRole("link", { name: "Workshop", current: "page" })).toBe(workshop);
  expect(document.activeElement).toBe(workshop);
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
  expect(await screen.findByText("Projects settings are not available here.")).toBeTruthy();
  expect(categories().queryByRole("link", { name: "Projects" })).toBeNull();
  expect(categories().getByRole("link", { name: "Workshop", current: "page" })).toBeTruthy();
  expect(categories().queryByRole("link", { name: "Filament" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  expect(api.navigations()).toEqual([]);
});

test("returns focus to Workshop when the focused Projects category disappears", async () => {
  const api = homeAssistantApi();
  let finish = () => {};
  const pending = new Promise<{ status: number }>((resolve) => {
    finish = () => resolve({ status: 503 });
  });
  api.route(`GET ${settingsPath}`, () => pending);
  api.route(`GET ${storagePath}`, () => pending);
  window.history.replaceState(null, "", "/settings");
  render(<Settings />);
  const projects = categories().getByRole("link", { name: "Projects" });
  projects.focus();
  await userEvent.setup().keyboard("{Enter}");
  expect(document.activeElement).toBe(projects);
  finish();
  await screen.findByText("Projects settings are not available here.");
  const workshop = categories().getByRole("link", { name: "Workshop", current: "page" });
  expect(document.activeElement === workshop).toBe(true);
});
