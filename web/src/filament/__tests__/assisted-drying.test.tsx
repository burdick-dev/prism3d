import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { active, base, button, dryer, field, findButton, openDryer, selfHosted, session } from "./automatic-fixtures";
import { openSpool, run } from "./drying-fixtures";
import { chip, DRYER, places } from "./place-fixtures";
import { spool12 } from "./spool-fixtures";

const assisted = `/api/filament/assisted-drying/${DRYER}`;
const targets = { target_seconds: 5400, target_temperature_celsius: 55, peak_temperature_celsius: null };
const running = {
  ...active,
  ...targets,
  started_at: new Date(Date.now() - 30000).toISOString(),
  watts: null,
  peak_watts: null,
  detected_start: null,
  last_reading: null,
};
const finish = `${assisted}/${active.id}/finish`;
const degrees = () => field("Target temperature (°C)");
const hours = () => field("Target duration (hours)");
const dialog = () => within(screen.getByRole("dialog"));

async function add(user: ReturnType<typeof openDryer>["user"], code: string) {
  await user.click(await findButton("Add a spool"));
  const picker = within(screen.getByRole("dialog", { name: "Add a spool to this session" }));
  await user.type(picker.getByRole("searchbox"), code);
  await user.click(picker.getByRole("button", { name: new RegExp(code) }));
}

test("a Member plans by keyboard without a meter; agreeing guidance fills both targets without moving stock", async () => {
  const { api, user } = openDryer({ power_linked: false }, "member", selfHosted);
  const open = await findButton("Plan a session");
  open.focus();
  await user.keyboard("{Enter}");
  expect(button("Continue")).toHaveProperty("disabled", true);
  await user.click(button("Add a spool"));
  await user.click(within(screen.getByRole("dialog", { name: /Add a spool/ })).getByText("Cancel"));
  await add(user, "B3XR9");
  await add(user, "M2FZC");
  await user.click(button("Continue"));
  expect(degrees().value).toBe("50");
  expect(hours().value).toBe("6");
  await user.click(button("Back"));
  await user.click(button(/Remove Azure Blue/));
  await user.click(button("Continue"));
  degrees().focus();
  await user.tab();
  expect(document.activeElement).toBe(hours());
  await user.clear(hours());
  await user.type(hours(), "1,5");
  api.route(`POST ${assisted}`, () => {
    api.route(`GET ${base}`, { body: { ...dryer, sessions: [running] } });
    return { status: 201, body: { id: running.id } };
  });
  await user.click(button("Start session"));
  await findButton("View session");
  expect(api.sent("POST", assisted)[0]?.body).toEqual({
    spools: ["M2FZC"],
    target_temperature_celsius: 50,
    target_hours: 1.5,
  });
  expect(api.sent("PUT", "/api/filament/spools/M2FZC/place")).toHaveLength(0);
});

test("conflicting guidance never blends temperatures or times; invalid targets stay local", async () => {
  const { user, api } = openDryer();
  await user.click(await findButton("Plan a session"));
  await add(user, "M2FZC");
  await add(user, "P5TGH");
  await user.click(button("Continue"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("guidance_differs");
  expect(degrees().value).toBe("");
  expect(hours().value).toBe("");
  await user.type(degrees(), "151");
  await user.type(hours(), "0");
  await user.click(button("Start session"));
  expect(screen.getByText(/Enter a temperature/)).toBeTruthy();
  expect(screen.getByText(/Enter hours above/)).toBeTruthy();
  expect(api.sent("POST", assisted)).toHaveLength(0);
});

test("missing guidance requires manual targets and a detected run is identified explicitly", async () => {
  const { user, api } = openDryer({ sessions: [active] }, "admin");
  api.route("GET /api/filament/places", {
    body: { ...places, not_placed: [chip("ABCDE", "Blue", { filament: null })] },
  });
  expect(await findButton("Add a plan")).toBeTruthy();
  await user.click(button("Add a plan"));
  await add(user, "ABCDE");
  await user.click(button("Continue"));
  expect(screen.getByText(/No complete drying guidance/)).toBeTruthy();
  expect(degrees().value).toBe("");
  expect(hours().value).toBe("");
  await user.type(degrees(), "55");
  await user.type(hours(), "1.5");
  api.route(`POST ${assisted}`, { status: 409 });
  await user.click(button("Add plan to this run"));
  await screen.findByText(/Close and reopen/);
  expect(api.sent("POST", assisted)[0]?.body).toMatchObject({ detected_id: active.id, spools: ["ABCDE"] });
  expect(button("Add plan to this run")).toHaveProperty("disabled", true);
});

test("manual finish can be adjusted without changing targets; invalid finishes are refused", async () => {
  const { user, api } = openDryer({ sessions: [running] });
  await user.click(await findButton("View session"));
  expect(dialog().getByText("Remaining")).toBeTruthy();
  expect(dialog().getByText("No measurements reported.")).toBeTruthy();
  await user.click(button("Finish session"));
  await user.click(button("Cancel"));
  await user.click(button("Finish session"));
  fireEvent.change(field("Finished"), { target: { value: "2999-01-01T00:00" } });
  await user.click(button("Finish session"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("finish");
  expect(api.sent("POST", finish)).toHaveLength(0);
  const end = new Date(Date.now() - 5000);
  const local = new Date(end.getTime() - end.getTimezoneOffset() * 60000).toISOString().slice(0, 19);
  fireEvent.change(field("Finished"), { target: { value: local } });
  api.route(`POST ${finish}`, { status: 204 });
  await user.click(button("Finish session"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(api.sent("POST", finish)[0]?.body).toEqual({
    revision: running.revision,
    finished_at: new Date(local).toISOString(),
  });
});

test("an interrupted overrun keeps ticking and the reminder cannot finish a session", async () => {
  const { user, api } = openDryer({ sessions: [{ ...running, target_seconds: 1, power_interrupted: true }] });
  await user.click(await findButton("View session"));
  expect(dialog().getByText(/past the target duration/)).toBeTruthy();
  expect(dialog().getByText(/timer continues/)).toBeTruthy();
  expect(api.sent("POST", finish)).toHaveLength(0);
  await user.click(button("Close"));
});

test("standby replaces a pending confirmation with actual measurements and preserves correction access", async () => {
  const { user, api, changed } = openDryer({ sessions: [{ ...active, ...targets }] });
  await user.click(await findButton("View session"));
  expect(dialog().getByText("Power now")).toBeTruthy();
  await user.click(button("Finish session"));
  const saved = { ...session, ...targets, peak_temperature_celsius: 47 };
  api.route(`GET ${base}`, { body: { ...dryer, sessions: [saved] } });
  await changed();
  await screen.findByText(/Power stayed at standby/);
  expect(screen.queryByRole("button", { name: "Finish session" })).toBeNull();
  expect(dialog().getByText(/47 °C · Linked temperature sensor/)).toBeTruthy();
  await user.click(dialog().getByText("Correct session"));
  expect(dialog().getByText(/55 °C for 1 h 30 min/)).toBeTruthy();
  expect(api.sent("POST", finish)).toHaveLength(0);
});

test("Guest can monitor an assisted session but not change it", async () => {
  const { user } = openDryer({ sessions: [running] }, "guest");
  await user.click(await findButton("View session"));
  expect(dialog().getByText(/View only/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /plan|Finish session/i })).toBeNull();
});

test("history distinguishes measured temperature, target and actual spool duration", async () => {
  const record = run("one", {
    ...targets,
    automatic_session_id: running.id,
    temperature_celsius: null,
    hours: 1,
    peak_temperature_celsius: 46.25,
    detected_finish: true,
  });
  await openSpool({ ...spool12, drying: [record, { ...record, id: "two", detected_finish: false, corrected: true }] });
  expect(screen.getByText("Assisted · finished by detected standby")).toBeTruthy();
  expect(screen.getByText("Assisted · finished by hand · times corrected")).toBeTruthy();
  expect(screen.getAllByText(/Target: 55 °C for 1 h 30 min/)).toHaveLength(2);
  expect(screen.getAllByText(/Session peak temperature: 46.3 °C/)).toHaveLength(2);
});
