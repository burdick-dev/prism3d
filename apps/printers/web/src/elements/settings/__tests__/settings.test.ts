import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fixture, member, status } from "../../../settings/__tests__/fixture";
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
