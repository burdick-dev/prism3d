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
const cameras = {
  live_feeds: "all",
  max_live_feeds: 2,
  snapshot_interval_seconds: 10,
  show_without_camera: true,
  profile_scope: "profile-one",
};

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
  { max_fps: 4 },
  { max_live_feeds: 0 },
  { snapshot_interval_seconds: 14 },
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

test("a failed recording policy save preserves the prior choice; losing access removes the card", async () => {
  const view = mount({
    [`GET ${history}`]: () => Response.json({ threshold: "first_flow", revision }),
    [`PUT ${history}`]: () => status(502),
  });
  const select = await view.screen.findByRole<HTMLSelectElement>("combobox", { name: "Record a print at" });
  fireEvent.change(select, { target: { value: "completion" } });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(select.value).toBe("first_flow");
  view.route(`PUT ${history}`, () => status(403));
  view.route(`GET ${history}`, () => status(403));
  const retry = view.screen.getByRole<HTMLSelectElement>("combobox", { name: "Record a print at" });
  expect(retry.disabled).toBe(false);
  fireEvent.change(retry, { target: { value: "acceptance" } });
  await waitFor(() => expect(view.sent(`PUT ${history}`)).toHaveLength(2));
  await waitFor(() => expect(view.screen.queryByRole("region", { name: "Print history" }) === null).toBe(true));
});

test("an expired workshop session requests sign-in instead of showing recording policy", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${history}`]: () => pending.promise });
  const location = view.document.defaultView?.location;
  if (!location) throw new Error("Fixture must own a location");
  using assign = spyOn(location, "assign").mockImplementation(() => {});
  pending.resolve(status(401));
  await waitFor(() => expect(assign).toHaveBeenCalledTimes(1));
  expect(view.screen.queryByRole("region", { name: "Print history" })).toBeNull();
});

test("the recording card distinguishes a pending or malformed result from a saved threshold", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${history}`]: () => pending.promise });
  const card = within(await view.screen.findByRole("region", { name: "Print history" }));
  expect(card.getByRole("status").textContent).toBe("Loading the recording threshold…");
  pending.resolve(Response.json({ threshold: "first_flow", revision: "not-a-revision" }));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(card.queryByRole("combobox")).toBeNull();
  view.route(`GET ${history}`, () => Response.json({ threshold: "first_flow", revision }));
  fireEvent.click(card.getByRole("button", { name: "Try again" }));
  await card.findByRole("combobox", { name: "Record a print at" });
});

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
