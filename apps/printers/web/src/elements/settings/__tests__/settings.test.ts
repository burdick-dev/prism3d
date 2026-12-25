import { expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fixture, member, settle, status } from "../../../settings/__tests__/fixture";
import { element } from "../settings";

const mount = (routes: Parameters<typeof fixture>[2], input?: Parameters<typeof fixture>[3]) =>
  fixture("printers-settings", element, routes, input);

const display = "/api/printers/display-preference";
const camera = "/api/printers/camera-preferences";
const history = "/api/printers/recording-policy";
const revision = "67156da3-620e-499c-889b-8359d95ddd16";
const otherRevision = "1896056c-abd2-4660-9835-8a297c78f4b4";
const layout = { default_view: "cards", profile_scope: "profile-one" };
const historyCard = { name: "Print history" };
const thresholdControl = { name: "Record a print at" };
const cameraCard = { name: "Cameras view" };
const rateControl = { name: "Maximum frame rate" };
const cameras = {
  live_feeds: "all",
  max_live_feeds: 2,
  snapshot_interval_seconds: 10,
  show_without_camera: true,
  profile_scope: "profile-one",
};

test("each Printers card requests its own Help page without opening a settings editor", async () => {
  const view = mount({
    [`GET ${display}`]: () => Response.json(layout),
    [`GET ${camera}`]: () => Response.json(cameras),
    [`GET ${history}`]: () => Response.json({ threshold: "first_flow", revision }),
  });
  await view.screen.findByRole("combobox", thresholdControl);
  const entries: unknown[] = [];
  view.element.addEventListener("learn-more", (event) => {
    if (event instanceof CustomEvent) entries.push(event.detail);
  });
  for (const name of ["Fleet display", "Cameras view", "Streaming overlays", "Print history"]) {
    const card = within(view.screen.getByRole("region", { name }));
    fireEvent.click(card.getByRole("button", { name: "Learn more" }));
  }
  expect(entries).toEqual([
    "printers.fleet-display",
    "printers.cameras-view",
    "printers.streaming-overlays",
    "printers.print-history",
  ]);
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test("keeps the default-view draft across categories, restores focus and only writes a changed layout", async () => {
  let saved = layout;
  const view = mount({
    [`GET ${display}`]: () => Response.json(saved),
    [`PUT ${display}`]: () => {
      saved = { ...layout, default_view: "cameras" };
      return status(204);
    },
  });
  const trigger = await view.screen.findByRole("button", { name: "Default view: Cards" });
  const question = view.screen.getByRole("button", { name: "Help for Default view" });
  const description = question.getAttribute("aria-describedby");
  if (!description) throw new Error("Missing default view description");
  const tip = view.document.getElementById(description);
  expect(tip?.getAttribute("role")).toBe("tooltip");
  expect(tip?.textContent?.trim().length).toBeGreaterThan("Default view".length);
  fireEvent.click(trigger);
  let dialog = await view.screen.findByRole("dialog", { name: "Default view" });
  view.element.settings = { ...view.settings, visible: false };
  await view.element.updateComplete;
  expect(view.screen.queryByRole("dialog")).toBeNull();
  view.element.settings = view.settings;
  dialog = await view.screen.findByRole("dialog", { name: "Default view" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(view.document.activeElement === trigger).toBe(true));
  expect(view.sent(`PUT ${display}`)).toEqual([]);
  fireEvent.click(trigger);
  dialog = await view.screen.findByRole("dialog", { name: "Default view" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Cameras" }));
  await view.screen.findByRole("button", { name: "Default view: Cameras" });
  expect(view.sent(`PUT ${display}`)).toEqual([{ default_view: "cameras", profile_scope: layout.profile_scope }]);
});

test("does not replay a stale fleet edit on the profile returned by readback", async () => {
  const view = mount({ [`GET ${display}`]: () => Response.json(layout), [`PUT ${display}`]: () => status(412) });
  fireEvent.click(await view.screen.findByRole("button", { name: "Default view: Cards" }));
  view.route(`GET ${display}`, () => Response.json({ default_view: "compact", profile_scope: "profile-two" }));
  fireEvent.click(within(await view.screen.findByRole("dialog")).getByRole("button", { name: "Cameras" }));
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("profile_changed");
  await view.screen.findByRole("button", { name: "Default view: Compact" });
  expect(view.sent(`PUT ${display}`)).toEqual([{ default_view: "cameras", profile_scope: "profile-one" }]);
});

test("changing the camera mode preserves a concurrently saved rate and reveals only limited-mode controls", async () => {
  const view = mount(
    {
      [`GET ${camera}`]: () => Response.json(cameras),
      [`PUT ${camera}`]: () => status(204),
    },
    { session: member },
  );
  const mode = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Live feeds" });
  const rate = view.screen.getByRole<HTMLSelectElement>("combobox", { name: "Maximum frame rate" });
  expect(rate.value).toBe("0");
  expect(view.screen.queryByRole("combobox", { name: "Maximum live feeds" })).toBeNull();
  view.route(`GET ${camera}`, () => Response.json({ ...cameras, live_feeds: "limited", max_fps: 10 }));
  fireEvent.change(mode, { target: { value: "limited" } });
  await view.screen.findByRole("combobox", { name: "Maximum live feeds" });
  expect(rate.value).toBe("10");
  expect(view.sent(`PUT ${camera}`)).toEqual([{ ...cameras, live_feeds: "limited" }]);
  expect(view.sent(`GET ${history}`)).toEqual([]);
  expect(view.screen.queryByRole("link", { name: "Open streaming overlays" })).toBeNull();
});

test("recording policy stays locked while saving and the next write uses the confirmed revision", async () => {
  const pending = Promise.withResolvers<Response>();
  let saved = { threshold: "first_flow", revision };
  const view = mount({
    [`GET ${history}`]: () => Response.json(saved),
    [`PUT ${history}`]: () => pending.promise,
  });
  const card = within(await view.screen.findByRole("region", historyCard));
  const choice = await card.findByRole<HTMLSelectElement>("combobox", thresholdControl);
  expect(card.getAllByText("Workshop")).toHaveLength(1);
  const help = view.document.getElementById(choice.getAttribute("aria-describedby") ?? "");
  expect(help?.isConnected && !!help.textContent?.trim()).toBe(true);
  expect(choice.value).toBe("first_flow");

  fireEvent.change(choice, { target: { value: "acceptance" } });
  await waitFor(() => expect(choice.disabled).toBe(true));
  saved = { threshold: "acceptance", revision: otherRevision };
  pending.resolve(Response.json(saved));
  await waitFor(() => expect(!choice.disabled && choice.value === "acceptance").toBe(true));
  view.route(`PUT ${history}`, () => {
    saved = { threshold: "completion", revision };
    return Response.json(saved);
  });
  fireEvent.change(choice, { target: { value: "completion" } });
  await waitFor(() => expect(!choice.disabled && choice.value === "completion").toBe(true));
  expect(view.sent(`PUT ${history}`)).toEqual([
    { threshold: "acceptance", revision },
    { threshold: "completion", revision: otherRevision },
  ]);
});

test("a recording-policy conflict reads the new revision and does not replay the old choice", async () => {
  const view = mount({
    [`GET ${history}`]: () => Response.json({ threshold: "first_flow", revision }),
    [`PUT ${history}`]: () => status(409),
  });
  const choice = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Record a print at" });
  view.route(`GET ${history}`, () => Response.json({ threshold: "acceptance", revision: otherRevision }));
  fireEvent.change(choice, { target: { value: "completion" } });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("changed");
  expect(choice.value).toBe("acceptance");
  expect(view.sent(`PUT ${history}`)).toEqual([{ threshold: "completion", revision }]);
  view.route(`PUT ${history}`, () => Response.json({ threshold: "completion", revision }));
  fireEvent.change(choice, { target: { value: "completion" } });
  await waitFor(() => expect(choice.disabled).toBe(false));
  expect(view.sent(`PUT ${history}`).at(-1)).toEqual({ threshold: "completion", revision: otherRevision });
  expect(view.screen.queryByRole("alert")).toBeNull();
});

test("omits absent sections rather than inventing profile defaults", async () => {
  const view = mount({}, { session: member });
  await waitFor(() => expect(view.availability.at(-1)).toBe(false));
  expect(view.screen.queryByRole("region", { name: "Fleet display" })).toBeNull();
  expect(view.screen.queryByRole("region", { name: "Cameras view" })).toBeNull();
});

test("choosing the displayed layout reads the current profile without sending a write", async () => {
  const view = mount({ [`GET ${display}`]: () => Response.json(layout) });
  fireEvent.click(await view.screen.findByRole("button", { name: "Default view: Cards" }));
  const dialog = within(await view.screen.findByRole("dialog"));
  const prior = view.sent(`GET ${display}`).length;
  view.route(`GET ${display}`, () => Response.json({ default_view: "compact", profile_scope: layout.profile_scope }));
  fireEvent.click(dialog.getByRole("button", { name: "Cards" }));
  await view.screen.findByRole("button", { name: "Default view: Compact" });
  expect(view.sent(`GET ${display}`).length).toBeGreaterThan(prior);
  expect(view.sent(`PUT ${display}`)).toHaveLength(0);
  expect(view.screen.queryByRole("alert")).toBeNull();
});

test("failed readback of a stale default view closes its editor until a current profile can be read", async () => {
  const view = mount({ [`GET ${display}`]: () => Response.json(layout), [`PUT ${display}`]: () => status(412) });
  fireEvent.click(await view.screen.findByRole("button", { name: "Default view: Cards" }));
  const dialog = within(await view.screen.findByRole("dialog"));
  view.route(`GET ${display}`, () => status(503));
  fireEvent.click(dialog.getByRole("button", { name: "Compact" }));
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.screen.queryByRole("button", { name: "Default view: Cards" })).toBeNull();
  view.route(`GET ${display}`, () => Response.json({ default_view: "cameras", profile_scope: "profile-two" }));
  fireEvent.click(view.screen.getByRole("button", { name: "Try again" }));
  await view.screen.findByRole("button", { name: "Default view: Cameras" });
  expect(view.sent(`PUT ${display}`)).toHaveLength(1);
});

test("opening a bad layout offers read retry, and an unchanged saved profile recovers on window focus", async () => {
  const view = mount({ [`GET ${display}`]: () => Response.json({ ...layout, default_view: "not-a-layout" }) });
  const card = within(await view.screen.findByRole("region", { name: "Fleet display" }));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  view.route(`GET ${display}`, () => Response.json(layout));
  fireEvent.click(card.getByRole("button", { name: "Try again" }));
  await card.findByRole("button", { name: "Default view: Cards" });
  view.route(`GET ${display}`, () => Response.json({ ...layout, default_view: "compact" }));
  view.document.defaultView?.dispatchEvent(new Event("focus"));
  await card.findByRole("button", { name: "Default view: Compact" });
});

test("a failed layout write leaves the chooser open; Escape dismisses it without a second write", async () => {
  const view = mount({ [`GET ${display}`]: () => Response.json(layout), [`PUT ${display}`]: () => status(503) });
  fireEvent.click(await view.screen.findByRole("button", { name: "Default view: Cards" }));
  const dialog = await view.screen.findByRole("dialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Compact" }));
  expect((await within(dialog).findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.sent(`PUT ${display}`)).toHaveLength(1);
});

test("every offered camera frame rate saves a number and Original saves zero", async () => {
  let saved = cameras;
  const view = mount({
    [`GET ${camera}`]: () => Response.json(saved),
    [`PUT ${camera}`]: (init) => {
      if (typeof init.body === "string") saved = { ...saved, ...JSON.parse(init.body) };
      return status(204);
    },
  });
  const rate = await view.screen.findByRole<HTMLSelectElement>("combobox", rateControl);
  expect(rate.value).toBe("0");
  expect(Array.from(rate.options, ({ value }) => value)).toEqual(["0", "1", "2", "5", "10", "15"]);
  for (const fps of [1, 2, 5, 10, 15, 0]) {
    const writes = view.sent(`PUT ${camera}`).length;
    fireEvent.change(rate, { target: { value: String(fps) } });
    await waitFor(() => expect(view.sent(`PUT ${camera}`)).toHaveLength(writes + 1));
    await waitFor(() => expect(!rate.disabled && rate.value === String(fps)).toBe(true));
  }
  expect(view.sent(`PUT ${camera}`)).toEqual([1, 2, 5, 10, 15, 0].map((max_fps) => ({ ...cameras, max_fps })));
});

test("pausing camera playback preserves the hidden feed and refresh limits", async () => {
  let saved = { ...cameras, live_feeds: "limited", max_fps: 5 };
  const view = mount({
    [`GET ${camera}`]: () => Response.json(saved),
    [`PUT ${camera}`]: (init) => {
      if (typeof init.body === "string") saved = { ...saved, ...JSON.parse(init.body) };
      return status(204);
    },
  });
  const card = within(await view.screen.findByRole("region", cameraCard));
  const feeds = await card.findByRole<HTMLSelectElement>("combobox", { name: "Maximum live feeds" });
  const interval = card.getByRole<HTMLSelectElement>("combobox", { name: "Refresh other tiles every" });
  const mode = card.getByRole<HTMLSelectElement>("combobox", { name: "Live feeds" });
  fireEvent.change(feeds, { target: { value: "16" } });
  await waitFor(() => expect(view.sent(`PUT ${camera}`)).toHaveLength(1));
  await waitFor(() => expect(!feeds.disabled && feeds.value === "16").toBe(true));
  fireEvent.change(interval, { target: { value: "120" } });
  await waitFor(() => expect(view.sent(`PUT ${camera}`)).toHaveLength(2));
  await waitFor(() => expect(!interval.disabled && interval.value === "120").toBe(true));
  fireEvent.change(mode, { target: { value: "paused" } });
  await waitFor(() => expect(view.sent(`PUT ${camera}`)).toHaveLength(3));
  await waitFor(() => expect(!mode.disabled && mode.value === "paused").toBe(true));
  expect(card.queryByRole("combobox", { name: "Maximum live feeds" })).toBeNull();
  expect(card.queryByRole("combobox", { name: "Refresh other tiles every" })).toBeNull();
  expect(card.getByRole<HTMLSelectElement>("combobox", rateControl).value).toBe("5");
  expect(view.sent(`PUT ${camera}`).at(-1)).toEqual({
    ...cameras,
    live_feeds: "paused",
    max_live_feeds: 16,
    snapshot_interval_seconds: 120,
  });
});

test("a failed camera write preserves the saved controls and accepts a new frame-rate change", async () => {
  let saved = { ...cameras, live_feeds: "limited", max_fps: 5 };
  const view = mount({ [`GET ${camera}`]: () => Response.json(saved), [`PUT ${camera}`]: () => status(503) });
  const rate = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Maximum frame rate" });
  const max = view.screen.getByRole<HTMLSelectElement>("combobox", { name: "Maximum live feeds" });
  const interval = view.screen.getByRole<HTMLSelectElement>("combobox", { name: "Refresh other tiles every" });
  const shown = view.screen.getByRole("switch");
  fireEvent.change(rate, { target: { value: "10" } });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(rate.value).toBe("5");
  view.route(`PUT ${camera}`, (init) => {
    if (typeof init.body === "string") saved = { ...saved, ...JSON.parse(init.body) };
    return status(204);
  });
  fireEvent.change(rate, { target: { value: "0" } });
  await waitFor(() => expect(saved.max_fps === 0 && !rate.disabled).toBe(true));
  fireEvent.change(max, { target: { value: "4" } });
  await waitFor(() => expect(saved.max_live_feeds === 4 && !max.disabled).toBe(true));
  fireEvent.change(interval, { target: { value: "60" } });
  await waitFor(() => expect(saved.snapshot_interval_seconds === 60 && !interval.disabled).toBe(true));
  fireEvent.click(shown);
  await waitFor(() => expect(shown.getAttribute("aria-checked")).toBe("false"));
  expect(saved).toEqual({
    ...cameras,
    live_feeds: "limited",
    max_live_feeds: 4,
    max_fps: 0,
    snapshot_interval_seconds: 60,
    show_without_camera: false,
  });
});

test("a rejected camera write reads the new profile and never applies its old-profile edit", async () => {
  const view = mount({ [`GET ${camera}`]: () => Response.json(cameras), [`PUT ${camera}`]: () => status(412) });
  const select = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Live feeds" });
  view.route(`GET ${camera}`, () => Response.json({ ...cameras, live_feeds: "paused", profile_scope: "profile-two" }));
  fireEvent.change(select, { target: { value: "limited" } });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("profile_changed");
  expect(select.value).toBe("paused");
  expect(view.sent(`PUT ${camera}`)).toEqual([{ ...cameras, live_feeds: "limited" }]);
});

test.each([
  { live_feeds: "unknown" },
  { max_fps: 3 },
  { max_fps: "5" },
  { max_fps: null },
  { max_live_feeds: 17 },
  { snapshot_interval_seconds: 11 },
  { show_without_camera: "yes" },
  { profile_scope: "" },
])("does not turn a malformed camera preference into an editable default: %p", async (bad) => {
  const view = mount({ [`GET ${camera}`]: () => Response.json({ ...cameras, ...bad }) });
  const card = within(await view.screen.findByRole("region", { name: "Cameras view" }));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(card.queryByRole("combobox")).toBeNull();
  view.route(`GET ${camera}`, () => Response.json(cameras));
  fireEvent.click(card.getByRole("button", { name: "Try again" }));
  await card.findByRole("combobox", { name: "Live feeds" });
});

test("camera read failure offers retry without exposing a default or sending a write", async () => {
  const view = mount({ [`GET ${camera}`]: () => status(503) });
  const card = within(await view.screen.findByRole("region", cameraCard));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(card.queryByRole("combobox", { name: "Live feeds" })).toBeNull();
  view.route(`GET ${camera}`, () => Response.json(cameras));
  fireEvent.click(card.getByRole("button", { name: "Try again" }));
  expect((await card.findByRole<HTMLSelectElement>("combobox", { name: "Live feeds" })).value).toBe("all");
  expect(view.sent(`PUT ${camera}`)).toEqual([]);
});

test("Fleet display and Cameras view each remain usable when the other is unavailable", async () => {
  const withoutCameras = mount({ [`GET ${display}`]: () => Response.json(layout) });
  await withoutCameras.screen.findByRole("button", { name: "Default view: Cards" });
  await waitFor(() => expect(withoutCameras.screen.queryByRole("region", cameraCard) === null).toBe(true));
  expect(withoutCameras.availability.at(-1)).toBe(true);

  const withoutDisplay = mount({ [`GET ${camera}`]: () => Response.json(cameras) });
  await withoutDisplay.screen.findByRole("combobox", { name: "Live feeds" });
  await waitFor(() =>
    expect(withoutDisplay.screen.queryByRole("region", { name: "Fleet display" }) === null).toBe(true),
  );
  expect(withoutDisplay.availability.at(-1)).toBe(true);
});

test("blocks a stale recording policy after a failed conflict readback and then recovers", async () => {
  const view = mount({
    [`GET ${history}`]: () => Response.json({ threshold: "first_flow", revision }),
    [`PUT ${history}`]: () => status(409),
  });
  const threshold = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Record a print at" });
  view.route(`GET ${history}`, () => status(503));
  fireEvent.change(threshold, { target: { value: "completion" } });
  const retry = await view.screen.findByRole("button", { name: "Try again" });
  expect(threshold.disabled).toBe(true);
  view.route(`GET ${history}`, () => Response.json({ threshold: "acceptance", revision: otherRevision }));
  fireEvent.click(retry);
  await waitFor(() => expect(threshold.value).toBe("acceptance"));
  expect(threshold.disabled).toBe(false);
  expect(view.sent(`PUT ${history}`)).toHaveLength(1);
});

test("a failed recording policy save preserves the last confirmed threshold and allows retry", async () => {
  const view = mount({
    [`GET ${history}`]: () => Response.json({ threshold: "first_flow", revision }),
    [`PUT ${history}`]: () => status(502),
  });
  const select = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Record a print at" });
  fireEvent.change(select, { target: { value: "completion" } });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(select.value).toBe("first_flow");
  expect(select.disabled).toBe(false);
  view.route(`PUT ${history}`, () => Response.json({ threshold: "completion", revision: otherRevision }));
  fireEvent.change(select, { target: { value: "completion" } });
  await waitFor(() => expect(!select.disabled && select.value === "completion").toBe(true));
  expect(view.sent(`PUT ${history}`)).toEqual([
    { threshold: "completion", revision },
    { threshold: "completion", revision },
  ]);
  expect(view.screen.queryByRole("alert")).toBeNull();
});

test("losing policy access during a save removes Print history but leaves Fleet display usable", async () => {
  const view = mount({
    [`GET ${display}`]: () => Response.json(layout),
    [`GET ${history}`]: () => Response.json({ threshold: "first_flow", revision }),
  });
  view.route(`PUT ${history}`, () => {
    view.route(`GET ${history}`, () => status(403));
    return status(403);
  });
  const select = await view.screen.findByRole<HTMLSelectElement>("combobox", thresholdControl);
  fireEvent.change(select, { target: { value: "acceptance" } });
  await waitFor(() => expect(view.screen.queryByRole("region", historyCard) === null).toBe(true));
  expect(view.sent(`PUT ${history}`)).toEqual([{ threshold: "acceptance", revision }]);
  await view.screen.findByRole("button", { name: "Default view: Cards" });
});

test("an expired workshop session requests sign-in with the exact current bookmark", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${history}`]: () => pending.promise });
  const frame = view.document.defaultView;
  if (!frame) throw new Error("Fixture must own a location");
  frame.history.replaceState(null, "", "about:/settings?category=printers#history");
  using assign = spyOn(frame.location, "assign").mockImplementation(() => {});
  pending.resolve(status(401));
  await waitFor(() => expect(assign.mock.calls).toEqual([["/login?next=%2Fsettings%3Fcategory%3Dprinters%23history"]]));
  expect(view.screen.queryByRole("region", historyCard)).toBeNull();
});

test.each([
  ["a failed read", () => status(503)],
  ["an unknown threshold", () => Response.json({ threshold: "heating", revision })],
  ["a malformed revision", () => Response.json({ threshold: "first_flow", revision: "not-a-revision" })],
])("Print history offers retry instead of an editable default after %s", async (_, failure) => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${history}`]: () => pending.promise });
  const card = within(await view.screen.findByRole("region", historyCard));
  await card.findByRole("status");
  expect(card.queryByRole("combobox")).toBeNull();
  pending.resolve(failure());
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(card.queryByRole("combobox")).toBeNull();
  view.route(`GET ${history}`, () => Response.json({ threshold: "acceptance", revision: otherRevision }));
  fireEvent.click(card.getByRole("button", { name: "Try again" }));
  expect((await card.findByRole<HTMLSelectElement>("combobox", thresholdControl)).value).toBe("acceptance");
  expect(view.sent(`PUT ${history}`)).toEqual([]);
});

test("a member can read Fleet display without reading or seeing Print history", async () => {
  const view = mount({ [`GET ${display}`]: () => Response.json(layout) }, { session: member });
  await view.screen.findByRole("button", { name: "Default view: Cards" });
  expect(view.screen.queryByRole("region", historyCard)).toBeNull();
  expect(view.sent(`GET ${history}`)).toEqual([]);
  expect(view.sent(`PUT ${history}`)).toEqual([]);
});

test.each([403, 404])(
  "a %i recording policy is omitted instead of keeping the contribution available",
  async (code) => {
    const view = mount({ [`GET ${history}`]: () => status(code) });
    await waitFor(() => expect(view.availability.at(-1)).toBe(false));
    expect(view.screen.queryByRole("region", historyCard)).toBeNull();
    expect(view.screen.queryByRole("alert")).toBeNull();
    // The release may still advertise overlays; the recording policy does not decide sidebar membership.
    expect(view.screen.getByRole("link", { name: "Open streaming overlays" }).getAttribute("href")).toBe(
      "/settings?category=printers&view=overlays",
    );
  },
);

test("settings links use the ingress path and preserve modified navigation", async () => {
  const ingressPath = "/api/hassio_ingress/fixture";
  const view = mount(
    { [`GET ${ingressPath}${history}`]: () => Response.json({ threshold: "first_flow", revision }) },
    { ingressPath },
  );
  const link = await view.screen.findByRole("link", { name: "Open streaming overlays" });
  const href = `${ingressPath}/settings?category=printers&view=overlays`;
  expect(link.getAttribute("href")).toBe(href);
  // Let the element handle the event first, then block native navigation of the fixture document.
  view.element.addEventListener(
    "click",
    (event) => {
      event.preventDefault();
    },
    { once: true },
  );
  fireEvent.click(link, { ctrlKey: true });
  expect(view.navigations).toEqual([]);
  fireEvent.click(link);
  expect(view.navigations).toEqual([href]);
  expect(view.screen.getByRole("link", { name: "Timelapse capture settings" }).getAttribute("href")).toBe(
    `${ingressPath}/timelapses?view=settings`,
  );
});

test("a previous profile's late write cannot put its old camera choices into the current card", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${camera}`]: () => Response.json(cameras), [`PUT ${camera}`]: () => pending.promise });
  const show = await view.screen.findByRole<HTMLButtonElement>("switch");
  fireEvent.click(show);
  await waitFor(() => expect(show.disabled).toBe(true));
  view.route(`GET ${camera}`, () => Response.json({ ...cameras, live_feeds: "paused", profile_scope: "new" }));
  const session = { ...view.settings.session, epoch: 2 };
  view.runtime.setSession(session);
  view.element.settings = { ...view.settings, session };
  pending.resolve(status(503));
  await waitFor(() =>
    expect(view.screen.queryByRole<HTMLSelectElement>("combobox", { name: "Live feeds" })?.value).toBe("paused"),
  );
  await settle();
  expect(view.screen.queryByRole("alert")).toBeNull();
  expect(view.screen.getByRole("switch").getAttribute("aria-checked")).toBe("true");
});

test("a late successful camera save cannot undo focus readback for the current profile", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${camera}`]: () => Response.json(cameras), [`PUT ${camera}`]: () => pending.promise });
  const mode = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Live feeds" });
  fireEvent.change(mode, { target: { value: "limited" } });
  await waitFor(() => expect(mode.disabled).toBe(true));
  view.route(`GET ${camera}`, () => Response.json({ ...cameras, live_feeds: "paused", profile_scope: "profile-two" }));
  view.document.defaultView?.dispatchEvent(new Event("focus"));
  await waitFor(() => expect(mode.value).toBe("paused"));
  pending.resolve(status(204));
  await waitFor(() => expect(!mode.disabled && mode.value === "paused").toBe(true));
  expect(view.screen.queryByRole("combobox", { name: "Maximum live feeds" })).toBeNull();
  expect(view.sent(`PUT ${camera}`)).toEqual([{ ...cameras, live_feeds: "limited" }]);
});
