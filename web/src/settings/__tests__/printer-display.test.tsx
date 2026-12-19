import { expect, test } from "bun:test";
import { act, render, screen, waitForElementToBeRemoved, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { Settings } from "../settings";

const path = "/api/printers/display-preference";
const profile = "67156da3-620e-499c-889b-8359d95ddd16";
const otherProfile = "1896056c-abd2-4660-9835-8a297c78f4b4";

test("only a changed choice in the Default view dialog saves the starting layout", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: { default_view: "cards", profile_scope: profile } },
    [`PUT ${path}`]: { status: 204 },
  });
  window.history.replaceState(null, "", "/settings?category=printers");
  const user = userEvent.setup();
  render(<Settings />);
  const choose = await screen.findByRole("button", { name: "Default view: Cards" });
  expect(screen.getByRole("link", { name: "Printers", current: "page" })).toBeTruthy();

  await user.click(choose);
  let dialog = await screen.findByRole("dialog", { name: "Default view" });
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(api.sent("PUT", path)).toHaveLength(0);
  expect(document.activeElement === choose).toBe(true);

  await user.click(choose);
  dialog = await screen.findByRole("dialog", { name: "Default view" });
  await user.click(within(dialog).getByRole("button", { name: "Compact" }));
  expect(await screen.findByRole("button", { name: "Default view: Compact" })).toBeTruthy();
  expect(api.sent("PUT", path).map(({ body }) => body)).toEqual([{ default_view: "compact", profile_scope: profile }]);
});

test("a signed-out visitor opening the Printers settings deep link can still use General", async () => {
  fakeApi({ [`GET ${path}`]: { status: 401 } });
  window.history.replaceState(null, "", "/settings?category=printers");
  render(<Settings />);
  await waitForElementToBeRemoved(screen.getByRole("link", { name: "Printers" }));
  expect(screen.getByRole("link", { name: "General", current: "page" })).toBeTruthy();
});

test("an unknown saved layout offers a retry rather than displaying an incorrect default", async () => {
  const api = fakeApi({ [`GET ${path}`]: { body: { default_view: "other", profile_scope: profile } } });
  window.history.replaceState(null, "", "/settings?category=printers");
  render(<Settings />);
  expect(await screen.findByText("Could not read the default view.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^Default view:/ })).toBeNull();

  api.route(`GET ${path}`, { body: { default_view: "compact", profile_scope: profile } });
  await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("button", { name: "Default view: Compact" })).toBeTruthy();
  expect(api.sent("PUT", path)).toHaveLength(0);
});

test("a stale chooser reloads the new profile's default instead of retrying its save", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: { default_view: "cards", profile_scope: profile } },
    [`PUT ${path}`]: { status: 412 },
  });
  window.history.replaceState(null, "", "/settings?category=printers");
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Default view: Cards" }));
  const chooser = within(screen.getByRole("dialog", { name: "Default view" }));
  api.route(`GET ${path}`, {
    body: { default_view: "cards", profile_scope: otherProfile },
  });
  await user.click(chooser.getByRole("button", { name: "Compact" }));
  expect(await screen.findByText(/Your signed-in profile changed/)).toBeTruthy();
  expect(screen.queryByRole("dialog", { name: "Default view" })).toBeNull();
  expect(screen.getByRole("button", { name: "Default view: Cards" })).toBeTruthy();
  expect(api.sent("GET", path)).toHaveLength(2);
  expect(api.sent("PUT", path).map(({ body }) => body)).toEqual([{ default_view: "compact", profile_scope: profile }]);
});

test("failing to refresh a stale chooser hides the old profile's layout and offers retry", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: { default_view: "cards", profile_scope: profile } },
    [`PUT ${path}`]: { status: 412 },
  });
  window.history.replaceState(null, "", "/settings?category=printers");
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Default view: Cards" }));
  api.route(`GET ${path}`, { status: 503 });
  await user.click(
    within(screen.getByRole("dialog", { name: "Default view" })).getByRole("button", { name: "Compact" }),
  );
  expect(await screen.findByText("Could not read the default view.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Default view: Cards" })).toBeNull();

  api.route(`GET ${path}`, { body: { default_view: "compact", profile_scope: otherProfile } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("button", { name: "Default view: Compact" })).toBeTruthy();
  expect(api.sent("PUT", path)).toHaveLength(1);
});

test("returning focus to Settings reads the new profile's default", async () => {
  const api = fakeApi({ [`GET ${path}`]: { body: { default_view: "cards", profile_scope: profile } } });
  window.history.replaceState(null, "", "/settings?category=printers");
  render(<Settings />);
  await screen.findByRole("button", { name: "Default view: Cards" });
  api.route(`GET ${path}`, { body: { default_view: "compact", profile_scope: otherProfile } });
  act(() => window.dispatchEvent(new Event("focus")));
  expect(await screen.findByRole("button", { name: "Default view: Compact" })).toBeTruthy();
});

test("choosing the displayed default checks for a profile switch without sending a write", async () => {
  const api = fakeApi({ [`GET ${path}`]: { body: { default_view: "cards", profile_scope: profile } } });
  window.history.replaceState(null, "", "/settings?category=printers");
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Default view: Cards" }));
  api.route(`GET ${path}`, { body: { default_view: "compact", profile_scope: otherProfile } });
  await user.click(within(screen.getByRole("dialog", { name: "Default view" })).getByRole("button", { name: "Cards" }));
  expect(await screen.findByRole("button", { name: "Default view: Compact" })).toBeTruthy();
  expect(api.sent("PUT", path)).toHaveLength(0);
});
