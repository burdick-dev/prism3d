import { expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { settings, settingsPath } from "../../projects/__tests__/fixtures";
import { open, path, read } from "../connected-accounts/__tests__/fixtures";
import { Settings } from "../settings";
import { homeAssistantApi } from "./home-assistant-fixtures";

async function travel(direction: "back" | "forward") {
  await act(async () => {
    const restored = new Promise((resolve) => window.addEventListener("popstate", resolve, { once: true }));
    window.history[direction]();
    await restored;
  });
}

test("Back suspends the account dialog, Forward restores the draft, and a new visit clears it", async () => {
  const { api, user } = open({ body: { enabled: true, connections: [] } }, "?category=projects");
  api.route(`GET ${settingsPath}`, { body: settings });
  render(<Settings />);
  expect(api.sent("GET", path)).toEqual([]);
  await user.click(await screen.findByRole("link", { name: "Manage connected accounts" }));
  await user.click(await screen.findByRole("button", { name: "Connect" }));
  const dialog = screen.getByRole("dialog", { name: "Prusa account" });
  await user.type(within(dialog).getByRole("textbox", { name: "Connection name" }), "Studio");
  await user.tab();
  await travel("back");
  expect(screen.getByRole("link", { name: "Manage connected accounts" })).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(dialog).toHaveProperty("open", false);
  await travel("forward");
  expect(screen.getByRole("dialog", { name: "Prusa account" })).toHaveProperty("open", true);
  expect(screen.getByRole("textbox", { name: "Connection name" })).toHaveProperty("value", "Studio");
  expect(api.sent("POST", `${path}/connect`)).toEqual([]);

  api.route(read, { status: 401 });
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(await screen.findByText(/Sign in to Prism3D first/)).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByDisplayValue("Studio")).toBeNull();
});

test("General shows provider controls alongside other settings without a second page or focus jump", async () => {
  const { user, show } = open({ body: { enabled: true, connections: [] } }, "");
  show();
  const card = await screen.findByRole("region", { name: "Connected accounts" });
  const prusa = within(await within(card).findByRole("group", { name: "Prusa Connect" }));
  expect(within(card).getByText("MyMiniFactory")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Manage connected accounts" })).toBeNull();
  expect(document.activeElement).not.toBe(card);
  await user.click(prusa.getByRole("button", { name: "Connect" }));
  expect(screen.getByRole("textbox", { name: "Connection name" })).toBeTruthy();
  expect(window.location.pathname + window.location.search + window.location.hash).toBe("/settings");
});

test("Library jumps to the General card and supports Back", async () => {
  const path = "/settings?category=projects";
  window.history.replaceState(null, "", path);
  const api = homeAssistantApi();
  api.route(`GET ${settingsPath}`, { body: settings });
  render(<Settings />);
  const user = userEvent.setup();
  const shortcut = within(await screen.findByRole("region", { name: "Connected accounts" }));
  expect(shortcut.getByText("Your profile")).toBeTruthy();
  expect(shortcut.queryByText("MyMiniFactory")).toBeNull();
  await user.click(shortcut.getByRole("link", { name: "Manage connected accounts" }));
  expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
  expect(screen.getByRole("link", { name: "General", current: "page" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole("region", { name: "Connected accounts" }));
  expect(screen.getByText("MyMiniFactory")).toBeTruthy();
  await travel("back");
  expect(window.location.pathname + window.location.search).toBe(path);
  expect(screen.getByRole("link", { name: "Manage connected accounts" })).toBeTruthy();
});

test("an old Library bookmark opens General accounts even without the Projects service", async () => {
  window.history.replaceState(null, "", "/settings?category=projects#community-accounts");
  homeAssistantApi();
  render(<Settings />);
  expect(await screen.findByText("MyMiniFactory")).toBeTruthy();
  expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  await userEvent.setup().click(screen.getByRole("link", { name: "General", current: "page" }));
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
});
