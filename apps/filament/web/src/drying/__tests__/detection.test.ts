import { expect, test } from "bun:test";
import { waitFor } from "@testing-library/dom";
import {
  AUTOMATIC,
  active,
  CODE,
  click,
  closed,
  config,
  dialog,
  dryer,
  enter,
  field,
  json,
  local,
  NAME,
  openDryer,
  openManage,
  PLACES,
  status,
  submit,
} from "./fixture";

const start = "Start at or above (W)";
const standby = "Standby at or below (W)";
const startAfter = "Confirm start after (seconds)";
const stopAfter = "Confirm finish after (seconds)";

async function settings(screen: ReturnType<typeof openManage>["screen"], enabled = false) {
  await click(screen, "Manage");
  const menu = await dialog(screen, `Manage ${NAME}`);
  await click(menu, `Automatic detection · ${enabled ? "On" : "Off"}`);
  return dialog(screen, "Automatic detection");
}

test("Admin explicitly configures and disables detection without operating the dryer", async () => {
  const { screen, requests, routes } = openManage();
  const setup = await settings(screen);
  await click(setup, "Turn on detection");
  await setup.findByLabelText(start);
  for (const [label, value] of [
    [start, "40"],
    [standby, "5"],
    [startAfter, "120"],
    [stopAfter, "900"],
  ] as const) {
    enter(setup, label, value);
  }
  routes.set(`PUT ${AUTOMATIC}`, () => {
    routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, config }));
    return status(204);
  });
  submit(setup, "Save detection");
  await closed(screen);
  const enabled = await settings(screen, true);
  await click(enabled, "Turn off detection");
  const confirm = await dialog(screen, "Turn off detection?");
  routes.set(`DELETE ${AUTOMATIC}`, status(204));
  await click(confirm, "Turn off detection");
  await closed(screen);
  expect(requests).toEqual([
    { method: "PUT", path: AUTOMATIC, body: config },
    { method: "DELETE", path: AUTOMATIC, body: null },
  ]);
});

test("no linked meter points Admin to settings without enabling detection", async () => {
  const { screen } = openManage({ power_linked: false, meter_name: null });
  const setup = await settings(screen);
  expect(setup.getByRole("link", { name: /Home Assistant/ }).getAttribute("href")).toBe("/settings");
  expect(setup.queryByRole("button", { name: "Turn on detection" })).toBeNull();
});

test("a Guest sees an active visit start and current watts but no inferred energy or write controls", async () => {
  const since = local("2026-01-02T12:05:00");
  const { screen, routes } = openDryer(
    {
      config,
      sessions: [
        {
          ...active,
          watts: 48,
          peak_watts: 51,
          energy_kwh: null,
          spools: [{ code: CODE, started_at: since, ended_at: null }],
        },
      ],
    },
    "guest",
  );
  routes.set(`GET ${PLACES}`, json({ places: [], not_placed: [] }));
  await click(screen, "View session");
  const sessionInfo = await dialog(screen, "Drying session");
  expect(sessionInfo.getByText("48 W").querySelector("small")?.textContent).toBe("Power now");
  expect(sessionInfo.getByText(`Unknown color · ${CODE} · since 12:05`).tagName).toBe("SPAN");
  expect(sessionInfo.queryByText("Energy so far")).toBeNull();
  expect(sessionInfo.queryByRole("button", { name: "Correct session" })).toBeNull();
});

test("threshold validation and refusals retain the Admin's draft", async () => {
  const { screen, requests, routes } = openManage({ config });
  const setup = await settings(screen, true);
  enter(setup, standby, "80");
  enter(setup, startAfter, "0.5");
  submit(setup, "Save detection");
  await waitFor(() => expect(field(setup, standby).getAttribute("aria-invalid")).toBe("true"));
  expect(field(setup, startAfter).getAttribute("aria-invalid")).toBe("true");
  expect(requests).toEqual([]);
  enter(setup, standby, "7.5");
  enter(setup, startAfter, "60");
  routes.set(`PUT ${AUTOMATIC}`, json({ error: "Rejected" }, 422));
  submit(setup, "Save detection");
  expect((await setup.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(field(setup, standby).value).toBe("7.5");
  expect(field(setup, startAfter).value).toBe("60");
});

test("a live active run makes an already open setup read only", async () => {
  const { screen, changed, routes } = openManage({ config });
  const setup = await settings(screen, true);
  expect(field(setup, standby).value).toBe("5");
  routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, config, sessions: [active] }));
  changed();
  expect((await setup.findByRole("alert")).getAttribute("data-error")).toBe("session_active");
  expect(setup.queryByRole("button", { name: "Save detection" })).toBeNull();
  expect(setup.queryByRole("button", { name: "Turn off detection" })).toBeNull();
});

test("Manage separates a move from historical recording, even if settings reads fail", async () => {
  const { screen, routes, shown, requests } = openManage();
  let opened = false;
  shown.onDry = () => {
    opened = true;
  };
  routes.set(`GET ${PLACES}`, status(503));
  routes.set(`GET ${AUTOMATIC}`, status(503));
  await click(screen, "Manage");
  const menu = await dialog(screen, `Manage ${NAME}`);
  await waitFor(() => expect(menu.getAllByRole("alert")).toHaveLength(2));
  expect(menu.getByRole("button", { name: "Move a spool here" })).toHaveProperty("disabled", true);
  await click(menu, "Record drying");
  expect(opened).toBe(true);
  expect(requests).toEqual([]);
});

test("the dryer move opens the existing placement workflow, not a drying form", async () => {
  const { screen, requests } = openManage();
  await click(screen, "Manage");
  await click(await dialog(screen, `Manage ${NAME}`), "Move a spool here");
  const move = await dialog(screen, `Add a spool to ${NAME}`);
  expect(move.getByRole("searchbox", { name: "Find a spool" })).toBeTruthy();
  expect(move.queryAllByRole("button", { name: "Save drying" })).toHaveLength(0);
  expect(requests).toEqual([]);
});

test("a detector configuration conflict reads the active run without retrying the write", async () => {
  const { screen, routes, requests } = openManage({ config });
  const setup = await settings(screen, true);
  routes.set(`PUT ${AUTOMATIC}`, () => {
    routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, config, sessions: [active] }));
    return status(409);
  });
  submit(setup, "Save detection");
  await waitFor(() => expect(setup.getByRole("alert").getAttribute("data-error")).toBe("session_active"));
  expect(setup.queryByRole("button", { name: "Save detection" })).toBeNull();
  expect(requests.map(({ method }) => method)).toEqual(["PUT"]);
});
