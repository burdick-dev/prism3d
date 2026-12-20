import { expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { settings, settingsPath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";
import { homeAssistantApi } from "./home-assistant-fixtures";

test.each(["/settings", "/settings?category=projects"])("opens accounts from %s and supports Back", async (path) => {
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
  expect(await screen.findByText(/nobody else in the workshop/i)).toBeTruthy();
  expect(screen.getByText("MyMiniFactory")).toBeTruthy();
  await act(async () => {
    const restored = new Promise((resolve) => window.addEventListener("popstate", resolve, { once: true }));
    window.history.back();
    await restored;
  });
  expect(window.location.pathname + window.location.search).toBe(path);
  expect(screen.getByRole("link", { name: "Manage connected accounts" })).toBeTruthy();
});

test("an old Library bookmark opens General accounts even without the Projects service", async () => {
  window.history.replaceState(null, "", "/settings?category=projects#community-accounts");
  homeAssistantApi();
  render(<Settings />);
  expect(await screen.findByText("MyMiniFactory")).toBeTruthy();
  expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
  await userEvent.setup().click(screen.getByRole("link", { name: "General", current: "page" }));
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
});
