import { expect, test } from "bun:test";
import { act, render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { Settings } from "../settings";

const path = "/api/printers/camera-preferences";
const displayPath = "/api/printers/display-preference";
const profile = "67156da3-620e-499c-889b-8359d95ddd16";
const otherProfile = "1896056c-abd2-4660-9835-8a297c78f4b4";
const defaults = {
  live_feeds: "all",
  max_live_feeds: 2,
  snapshot_interval_seconds: 10,
  show_without_camera: true,
  profile_scope: profile,
};

function open(routes: Parameters<typeof fakeApi>[0] = {}) {
  const api = fakeApi({
    [`GET ${displayPath}`]: { body: { default_view: "cards", profile_scope: profile } },
    [`GET ${path}`]: { body: defaults },
    ...routes,
  });
  window.history.replaceState(null, "", "/settings?category=printers");
  const view = render(<Settings />);
  return { ...view, api, user: userEvent.setup() };
}

const modeLabel = { name: "Live feeds" };
const liveFeeds = () => screen.findByRole<HTMLSelectElement>("combobox", modeLabel);
const frameRate = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Maximum frame rate" });
const maxFeeds = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Maximum live feeds" });
const refresh = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Refresh other tiles every" });
const showWithoutCamera = () =>
  screen.getByRole<HTMLButtonElement>("switch", { name: "Show printers without a camera" });

function openSavedPreferences() {
  const saved: typeof defaults & { max_fps?: number } = { ...defaults };
  const view = open({
    [`GET ${path}`]: () => ({ body: saved }),
    [`PUT ${path}`]: ({ body }) => {
      Object.assign(saved, body);
      return { status: 204 };
    },
  });
  return { ...view, saved };
}

test("a missing frame rate means Original, and every choice saves a numeric profile limit", async () => {
  const { api, user } = openSavedPreferences();
  await liveFeeds();
  const rate = frameRate();
  expect(rate.selectedOptions[0]?.textContent).toBe("Original");
  expect(Array.from(rate.options, (option) => option.textContent)).toEqual([
    "Original",
    "1 fps",
    "2 fps",
    "5 fps",
    "10 fps",
    "15 fps",
  ]);
  for (const fps of [1, 2, 5, 10, 15, 0]) {
    await user.selectOptions(rate, fps === 0 ? "Original" : `${fps} fps`);
    await waitFor(() => expect(api.sent("PUT", path).at(-1)?.body).toEqual({ ...defaults, max_fps: fps }));
    await waitFor(() => expect(rate.disabled).toBe(false));
    expect(rate.value).toBe(String(fps));
  }
});

test("a stale tab changing playback mode preserves a newer frame rate saved elsewhere", async () => {
  const { api, user, saved } = openSavedPreferences();
  const mode = await liveFeeds();
  expect(frameRate().value).toBe("0");
  saved.max_fps = 10;

  await user.selectOptions(mode, "Paused until played");
  await waitFor(() => expect(mode.value).toBe("paused"));
  expect(api.sent("PUT", path).at(-1)?.body).toEqual({ ...defaults, live_feeds: "paused" });
  expect(frameRate().value).toBe("10");
});

test("saves camera settings for the displayed profile and retains the limited settings when hidden", async () => {
  const { api, user } = openSavedPreferences();
  const mode = await liveFeeds();
  expect(mode.selectedOptions[0]?.textContent).toBe("All open tiles");
  expect(screen.queryByRole("combobox", { name: "Maximum live feeds" })).toBeNull();
  expect(showWithoutCamera().getAttribute("aria-checked")).toBe("true");

  await user.selectOptions(mode, "A set number");
  await waitFor(() => expect(maxFeeds().value).toBe("2"));
  await waitFor(() => expect(frameRate().disabled).toBe(false));
  await user.selectOptions(frameRate(), "5 fps");
  await waitFor(() => expect(frameRate().value).toBe("5"));
  await waitFor(() => expect(maxFeeds().disabled).toBe(false));
  await user.selectOptions(maxFeeds(), "16");
  await waitFor(() => expect(maxFeeds().value).toBe("16"));
  await waitFor(() => expect(refresh().disabled).toBe(false));
  await user.selectOptions(refresh(), "120 seconds");
  await waitFor(() => expect(refresh().value).toBe("120"));
  await waitFor(() => expect(mode.disabled).toBe(false));
  await user.selectOptions(mode, "Paused until played");
  await waitFor(() => expect(mode.value).toBe("paused"));
  expect(frameRate().value).toBe("5");
  expect(screen.queryByRole("combobox", { name: "Maximum live feeds" })).toBeNull();
  expect(screen.queryByRole("combobox", { name: "Refresh other tiles every" })).toBeNull();

  await waitFor(() => expect(showWithoutCamera().disabled).toBe(false));
  await user.click(showWithoutCamera());
  await waitFor(() => expect(showWithoutCamera().getAttribute("aria-checked")).toBe("false"));
  expect(api.sent("PUT", path).at(-1)?.body).toEqual({
    live_feeds: "paused",
    max_live_feeds: 16,
    snapshot_interval_seconds: 120,
    show_without_camera: false,
    profile_scope: profile,
  });
});

test("a rejected camera save reloads the new profile without moving the edit to it", async () => {
  const { api, user } = open({ [`PUT ${path}`]: { status: 412 } });
  const mode = await liveFeeds();
  api.route(`GET ${path}`, {
    body: { ...defaults, live_feeds: "limited", max_live_feeds: 4, max_fps: 10, profile_scope: otherProfile },
  });
  await user.selectOptions(mode, "Paused until played");
  const card = within(await screen.findByRole("region", { name: "Cameras view" }));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("profile_changed");
  expect((await liveFeeds()).value).toBe("limited");
  expect(maxFeeds().value).toBe("4");
  expect(frameRate().value).toBe("10");
  expect(api.sent("PUT", path).map(({ body }) => body)).toEqual([{ ...defaults, live_feeds: "paused" }]);
});

test("finishing an old profile's save after switching profiles leaves the new values in place", async () => {
  const pending = Promise.withResolvers<{ status: number }>();
  const { api, user } = open({ [`PUT ${path}`]: () => pending.promise });
  const mode = await liveFeeds();
  await user.selectOptions(mode, "A set number");
  await waitFor(() => expect(frameRate().disabled).toBe(true));
  api.route(`GET ${path}`, { body: { ...defaults, live_feeds: "paused", profile_scope: otherProfile } });
  act(() => window.dispatchEvent(new Event("focus")));
  await waitFor(() => expect(mode.value).toBe("paused"));

  pending.resolve({ status: 204 });
  await waitFor(() => expect(mode.disabled).toBe(false));
  expect(mode.value).toBe("paused");
  expect(screen.queryByRole("combobox", { name: "Maximum live feeds" })).toBeNull();
});

test("a failed camera write preserves the saved settings and allows another edit", async () => {
  const { api, user } = open({ [`PUT ${path}`]: { status: 503 } });
  await user.selectOptions(await liveFeeds(), "A set number");
  const card = within(screen.getByRole("region", { name: "Cameras view" }));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect((await liveFeeds()).value).toBe("all");
  expect(screen.queryByRole("combobox", { name: "Maximum live feeds" })).toBeNull();

  api.route(`PUT ${path}`, { status: 204 });
  api.route(`GET ${path}`, { body: { ...defaults, live_feeds: "limited" } });
  await user.selectOptions(await liveFeeds(), "A set number");
  await waitFor(() => expect(maxFeeds().value).toBe("2"));
  expect(card.queryByRole("alert")).toBeNull();
});

test("a read failure offers retry rather than allowing edits with an unknown profile", async () => {
  const { api, user } = open({ [`GET ${path}`]: { status: 503 } });
  const card = within(await screen.findByRole("region", { name: "Cameras view" }));
  const retry = await card.findByRole("button", { name: "Try again" });
  expect(card.queryByRole("combobox", { name: "Live feeds" })).toBeNull();
  api.route(`GET ${path}`, { body: defaults });
  await user.click(retry);
  expect((await liveFeeds()).value).toBe("all");
});

test.each([
  ["an unknown playback mode", { live_feeds: "unknown" }],
  ["an out-of-range limit", { max_live_feeds: 17 }],
  ["an unsupported frame rate", { max_fps: 3 }],
  ["a non-numeric frame rate", { max_fps: "5" }],
  ["a null frame rate", { max_fps: null }],
  ["an unsupported interval", { snapshot_interval_seconds: 11 }],
  ["a non-boolean visibility", { show_without_camera: "true" }],
  ["a missing profile scope", { profile_scope: "" }],
])("%s cannot become an editable camera preference", async (_label, invalid) => {
  open({ [`GET ${path}`]: { body: { ...defaults, ...invalid } } });
  const card = within(await screen.findByRole("region", { name: "Cameras view" }));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(card.queryByRole("combobox", modeLabel)).toBeNull();
});

test("an older server with no camera preferences still offers Fleet display", async () => {
  open({ [`GET ${path}`]: { status: 404 } });
  expect(await screen.findByRole("button", { name: "Default view: Cards" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Cameras view" })).toBeNull();
});

test("signed-out guests cannot edit camera preferences", async () => {
  open({ [`GET ${displayPath}`]: { status: 401 }, [`GET ${path}`]: { status: 401 } });
  await waitForElementToBeRemoved(screen.getByRole("link", { name: "Printers" }));
  expect(screen.queryByRole("region", { name: "Cameras view" })).toBeNull();
  expect(screen.getByRole("link", { name: "General", current: "page" })).toBeTruthy();
});

test("camera preferences keep the Printers category available even if Fleet display is unavailable", async () => {
  open({ [`GET ${displayPath}`]: { status: 404 } });
  expect((await liveFeeds()).value).toBe("all");
  expect(screen.getByRole("link", { name: "Printers", current: "page" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Fleet display" })).toBeNull();
});
