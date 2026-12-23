import { expect, test } from "bun:test";
import { waitFor, within } from "@testing-library/dom";
import {
  CODE,
  choose,
  click,
  closed,
  DRYER,
  DRYING,
  dialog,
  enter,
  field,
  json,
  local,
  NAME,
  openHistory,
  PLACES,
  run,
  SPOOL,
  spool,
  start,
  status,
  submit,
} from "./fixture";

async function record(screen: ReturnType<typeof openHistory>["screen"]) {
  await click(screen, "Record drying");
  return dialog(screen, "Record drying");
}

async function ready(form: Awaited<ReturnType<typeof record>>) {
  await form.findByRole("option", { name: NAME });
  await waitFor(() => expect(form.getByRole("button", { name: "Save drying" })).toHaveProperty("disabled", false));
}

test("historical drying defaults to the spool's dryer and catalog, then appears in history", async () => {
  const { screen, routes, requests } = openHistory();
  const form = await record(screen);
  await ready(form);
  expect(form.getByRole("combobox", { name: "Where" })).toHaveProperty("value", DRYER);
  expect(field(form, "Temperature").value).toBe("55");
  expect(field(form, "Time").value).toBe("6");
  enter(form, "Started", "2026-01-02T14:00");
  routes.set(`POST ${DRYING}`, () => {
    routes.set(`GET ${SPOOL}`, json({ ...spool, drying: [run("saved")] }));
    return json({ id: "saved" }, 201);
  });
  submit(form, "Save drying");
  await screen.findByRole("button", { name: /^Edit drying of / });
  await closed(screen);
  expect(requests.at(-1)?.body).toEqual({
    place: DRYER,
    spools: [CODE],
    temperature_celsius: 55,
    hours: 6,
    started_at: local("2026-01-02T14:00"),
    notes: null,
  });
});

test("manual drying can combine spools, use cooler guidance and keep notes without moving stock", async () => {
  const { screen, routes, requests } = openHistory();
  const form = await record(screen);
  await ready(form);
  await choose(form, "Where", "");
  await click(form, "+ Pick a spool");
  await choose(form, "Pick a spool", "M2FZC");
  expect(field(form, "Temperature").value).toBe("55");
  enter(form, "Time", "6,5 h");
  enter(form, "Temperature", "55 °C");
  enter(form, "Notes", "  Kitchen oven ");
  routes.set(`POST ${DRYING}`, json({ id: "saved" }, 201));
  submit(form, "Save drying");
  await closed(screen);
  expect(requests).toHaveLength(1);
  expect(requests[0]?.body).toMatchObject({
    place: null,
    spools: [CODE, "M2FZC"],
    temperature_celsius: 55,
    hours: 6.5,
    notes: "Kitchen oven",
  });
});

test("a refused record can be corrected in place and cannot be sent with no spool", async () => {
  const { screen, routes, requests } = openHistory();
  const form = await record(screen);
  await ready(form);
  routes.set(`POST ${DRYING}`, json({ error: "Refused" }, 422));
  submit(form, "Save drying");
  await form.findByRole("alert");
  await click(form, `Remove spool ${CODE}`);
  submit(form, "Save drying");
  await waitFor(() => expect(form.getByRole("alert").getAttribute("data-error")).toBe("invalid_run"));
  expect(requests).toHaveLength(1);
});

test("a record waits for the dryer lookup and only saves what Where displays if it fails", async () => {
  const { screen, routes, requests } = openHistory();
  const places = Promise.withResolvers<ReturnType<typeof status>>();
  routes.set(`GET ${PLACES}`, () => places.promise);
  const form = await record(screen);
  expect(form.getByRole("button", { name: "Save drying" })).toHaveProperty("disabled", true);
  places.resolve(status(503));
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("unread_stock");
  expect(form.getByRole("combobox", { name: "Where" })).toHaveProperty("value", "");
  routes.set(`POST ${DRYING}`, json({ id: "saved" }, 201));
  submit(form, "Save drying");
  await closed(screen);
  expect(requests.at(-1)?.body).toMatchObject({ place: null, spools: [CODE] });
});

test("when a saved run cannot be reread, old runs remain visible but cannot be edited", async () => {
  const { screen, routes } = openHistory({ drying: [run("prior")] });
  const form = await record(screen);
  await ready(form);
  routes.set(`POST ${DRYING}`, () => {
    routes.set(`GET ${SPOOL}`, status(503));
    return json({ id: "saved" }, 201);
  });
  submit(form, "Save drying");
  const history = within(await screen.findByRole("region", { name: "Drying" }));
  expect((await history.findByRole("alert")).getAttribute("data-error")).toBe("unread_history");
  expect(history.getAllByRole("listitem")).toHaveLength(1);
  expect(history.queryByRole("button", { name: /^Edit drying of / })).toBeNull();
});

test("edit preserves exact stored start and hours when only temperature changes", async () => {
  const duration = 0.0203129;
  const { screen, routes, requests } = openHistory({ drying: [run("typed", { started_at: start, hours: duration })] });
  await click(screen, /^Edit drying of /);
  const edit = await dialog(screen, "Edit drying");
  expect(field(edit, "Time").value).toBe(String(duration));
  enter(edit, "Temperature", "-6");
  submit(edit, "Save");
  expect((await edit.findByRole("alert")).getAttribute("data-error")).toBe("invalid_timing");
  expect(requests).toEqual([]);
  enter(edit, "Temperature", "52");
  routes.set(`PATCH ${DRYING}/typed`, status(204));
  submit(edit, "Save");
  await closed(screen);
  expect(requests.at(-1)?.body).toEqual({ temperature_celsius: 52, hours: duration, started_at: start });
});

test("changing the start and duration survives a dropped edit request and can be saved", async () => {
  const { screen, routes, requests } = openHistory({ drying: [run("typed")] });
  await click(screen, /^Edit drying of /);
  const edit = await dialog(screen, "Edit drying");
  enter(edit, "Time", "7.5");
  enter(edit, "Started", "2026-01-02T13:15");
  routes.set(`PATCH ${DRYING}/typed`, () => {
    throw new TypeError("Network disconnected");
  });
  submit(edit, "Save");
  expect((await edit.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(field(edit, "Time").value).toBe("7.5");
  expect(field(edit, "Started").value).toBe("2026-01-02T13:15");
  routes.set(`PATCH ${DRYING}/typed`, status(204));
  submit(edit, "Save");
  await closed(screen);
  expect(requests.at(-1)?.body).toEqual({ temperature_celsius: 55, hours: 7.5, started_at: local("2026-01-02T13:15") });
});

test("a phone can record but does not edit typed runs", async () => {
  const narrow = openHistory({ drying: [run("typed")] }, { narrow: true });
  const history = within(await narrow.screen.findByRole("region", { name: "Drying" }));
  expect(history.getByRole("button", { name: "Record" })).toBeTruthy();
  expect(history.queryByRole("button", { name: /edit/i })).toBeNull();
});

test("archived spools show existing drying history but cannot record", async () => {
  const archived = openHistory({ archived_at: start, drying: [run("typed")] });
  const past = within(await archived.screen.findByRole("region", { name: "Drying" }));
  expect(past.queryByRole("button", { name: "Record drying" })).toBeNull();
  expect(past.getAllByRole("listitem")).toHaveLength(1);
});
