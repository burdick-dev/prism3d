import { expect, setSystemTime, test } from "bun:test";
import { waitFor, within } from "@testing-library/dom";
import {
  AUTOMATIC,
  click,
  closed,
  correctionPath,
  dialog,
  dryer,
  json,
  local,
  openHistory,
  run,
  SPOOL,
  session,
  spool,
  status,
} from "./fixture";

const visit = run("older", {
  automatic_session_id: session.id,
  temperature_celsius: null,
  hours: 2 / 3600,
  session_peak_watts: 52,
  session_energy_kwh: 0.00009999999999,
  target_temperature_celsius: 55,
  target_seconds: 5400,
  peak_temperature_celsius: 46.25,
  detected_finish: true,
});
const allVisits = [...session.spools, ...session.spools.map((visit) => ({ ...visit, code: "B3XR9" }))];
const answer = {
  ...dryer,
  sessions: [
    { ...session, id: "latest" },
    { ...session, spools: allVisits },
  ],
};

test("history distinguishes target, measured temperature and short spool duration without manual Edit", async () => {
  const { screen } = openHistory({ drying: [visit] }, { narrow: true, role: "guest" });
  const history = within(await screen.findByRole("region", { name: "Drying" }));
  expect(history.getByText("2 s")).toBeTruthy();
  expect(history.getByText("Session peak 52 W · 0.0001 kWh")).toBeTruthy();
  expect(history.getByText("Target: 55 °C for 1 h 30 min")).toBeTruthy();
  expect(history.getByText("Session peak temperature: 46.3 °C · Linked temperature sensor")).toBeTruthy();
  expect(history.queryByRole("button")).toBeNull();
});

test("history correction sends the selected older session with every spool, not just the active visit", async () => {
  const { screen, routes, requests } = openHistory({ drying: [visit] });
  routes.set(`GET ${AUTOMATIC}`, json(answer));
  await click(screen, /^Correct session,/);
  const edit = await dialog(screen, "Correct session");
  await waitFor(() => expect(edit.getAllByRole("button", { name: /Whole session/ })).toHaveLength(2));
  routes.set(`PUT ${correctionPath}`, () => {
    routes.set(`GET ${SPOOL}`, json({ ...spool, drying: [{ ...visit, corrected: true }] }));
    return status(204);
  });
  await click(edit, "Save changes");
  await closed(screen);
  expect(requests.at(-1)?.body).toMatchObject({ revision: session.revision, spools: allVisits });
});

test("history discard clears the cached visit without navigating away", async () => {
  const { screen, routes } = openHistory({ drying: [visit] });
  routes.set(`GET ${AUTOMATIC}`, json(answer));
  await click(screen, /^Correct session,/);
  await click(await dialog(screen, "Correct session"), "Discard session");
  routes.set(`DELETE ${correctionPath}`, () => {
    routes.set(`GET ${SPOOL}`, json(spool));
    routes.set(`GET ${AUTOMATIC}`, json(dryer));
    return status(204);
  });
  await click(await dialog(screen, "Discard session?"), "Discard session");
  const history = within(await screen.findByRole("region", { name: "Drying" }));
  await waitFor(() => expect(history.queryAllByRole("listitem")).toHaveLength(0));
  expect(history.getByRole("button", { name: "Record drying" })).toBeTruthy();
});

test("an unreadable or missing full session can never be edited from its single spool visit", async () => {
  const { screen, routes } = openHistory({ drying: [visit] });
  routes.set(`GET ${AUTOMATIC}`, status(503));
  await click(screen, /^Correct session,/);
  const edit = await dialog(screen, "Correct session");
  expect((await edit.findByRole("alert")).getAttribute("data-error")).toBe("unread_session");
  routes.set(`GET ${AUTOMATIC}`, json(dryer));
  await click(edit, "Try again");
  await waitFor(() => expect(edit.queryAllByRole("alert")).toHaveLength(0));
  expect(edit.queryByRole("button", { name: "Save changes" })).toBeNull();
});

test("an AMS run may still be in progress or finished, but neither can be edited", async () => {
  const { screen } = openHistory({
    drying: [run("ongoing", { from_ams: true, unit: "AMS 3H", hours: null }), run("finished", { from_ams: true })],
  });
  const history = within(await screen.findByRole("region", { name: "Drying" }));
  expect(history.getAllByRole("listitem")).toHaveLength(2);
  expect(history.queryByRole("button", { name: /^Edit drying of / })).toBeNull();
});

test("only the typed run can be corrected; an active AMS run shows its elapsed time", async () => {
  const current = run("current-ams", {
    from_ams: true,
    unit: "AMS 3H",
    hours: null,
    started_at: local("2026-12-12T09:00:00"),
  });
  const recorded = run("past-ams", {
    from_ams: true,
    place: { code: "AMS", name: "H2D A" },
    hours: 8,
    temperature_celsius: 50,
    started_at: local("2026-12-10T08:00:00"),
  });
  const typed = run("manual", { started_at: local("2026-12-08T08:00:00") });
  setSystemTime(new Date(2026, 11, 12, 10, 20, 30));
  try {
    const { screen } = openHistory({ drying: [current, recorded, typed] });
    const history = within(await screen.findByRole("region", { name: "Drying" }));
    expect(history.getAllByRole("listitem")).toHaveLength(3);
    expect(history.getByText("Today · AMS 3H").tagName).toBe("STRONG");
    expect(history.getByText("Drying now · from the AMS").tagName).toBe("SMALL");
    expect(history.getByText("55 °C · 1 h 20 m so far").tagName).toBe("SPAN");
    expect(history.getByText("Dec 10 · H2D A").tagName).toBe("STRONG");
    expect(history.getByText("50 °C · 8 h").tagName).toBe("SPAN");
    expect(
      history.getAllByRole("button", { name: /^Edit drying/ }).map((button) => button.getAttribute("aria-label")),
    ).toEqual(["Edit drying of Dec 8 · Sunlu dryer"]);
  } finally {
    setSystemTime();
  }
});
