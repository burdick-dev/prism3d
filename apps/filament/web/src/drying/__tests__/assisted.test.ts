import { expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import {
  ASSISTED,
  AUTOMATIC,
  active,
  CODE,
  click,
  closed,
  dialog,
  dryer,
  enter,
  field,
  finishPath,
  json,
  local,
  openDryer,
  session,
  status,
  submit,
} from "./fixture";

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
const temperature = "Target temperature (°C)";
const duration = "Target duration (hours)";
type Screen = ReturnType<typeof openDryer>["screen"];

async function add(screen: Screen, code: string) {
  await click(screen, "Add a spool");
  const picker = await dialog(screen, "Add a spool to this session");
  enter(picker, "Find a spool", code);
  fireEvent.click(await picker.findByRole("button", { name: (name) => name.includes(code) }));
}

test("a plan without a meter uses agreeing guidance and never moves the selected spools", async () => {
  const { screen, routes, requests } = openDryer({ power_linked: false });
  await click(screen, "Plan a session");
  const plan = await dialog(screen, "Plan a drying session");
  expect(plan.getByRole("button", { name: "Continue" })).toHaveProperty("disabled", true);
  await add(screen, CODE);
  await add(screen, "B3XR9");
  await click(plan, "Continue");
  await plan.findByLabelText(temperature);
  expect(field(plan, temperature).value).toBe("55");
  expect(field(plan, duration).value).toBe("6");
  await click(plan, "Back");
  await click(plan, /Remove Black/);
  await click(plan, "Continue");
  await plan.findByLabelText(duration);
  enter(plan, duration, "1,5");
  routes.set(`POST ${ASSISTED}`, () => {
    routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, sessions: [running] }));
    return json({ id: running.id }, 201);
  });
  submit(plan, "Start session");
  await screen.findByRole("button", { name: "View session" });
  expect(requests).toEqual([
    {
      method: "POST",
      path: ASSISTED,
      body: {
        spools: [CODE],
        target_temperature_celsius: 55,
        target_hours: 1.5,
      },
    },
  ]);
});

test("conflicting guidance does not blend values; invalid targets stay local", async () => {
  const { screen, requests } = openDryer();
  await click(screen, "Plan a session");
  await add(screen, CODE);
  await add(screen, "M2FZC");
  const plan = await dialog(screen, "Plan a drying session");
  await click(plan, "Continue");
  expect((await plan.findByRole("alert")).getAttribute("data-error")).toBe("guidance_differs");
  expect(field(plan, temperature).value).toBe("");
  expect(field(plan, duration).value).toBe("");
  enter(plan, temperature, "151");
  enter(plan, duration, "0");
  submit(plan, "Start session");
  await waitFor(() => expect(field(plan, temperature).getAttribute("aria-invalid")).toBe("true"));
  expect(field(plan, duration).getAttribute("aria-invalid")).toBe("true");
  expect(requests).toEqual([]);
});

test("a plan with missing guidance can only be attached to the observed run explicitly", async () => {
  const { screen, routes, requests } = openDryer({ sessions: [active] });
  routes.set(`POST ${ASSISTED}`, status(409));
  await click(screen, "Add a plan");
  await add(screen, "ABCDE");
  const plan = await dialog(screen, "Plan a drying session");
  await click(plan, "Continue");
  expect((await plan.findByRole("alert")).getAttribute("data-error")).toBe("guidance_incomplete");
  expect(field(plan, temperature).value).toBe("");
  enter(plan, temperature, "55");
  enter(plan, duration, "1.5");
  submit(plan, "Add plan to this run");
  await waitFor(() =>
    expect(plan.getByRole("button", { name: "Add plan to this run" })).toHaveProperty("disabled", true),
  );
  expect(requests.at(-1)?.body).toMatchObject({ detected_id: active.id, spools: ["ABCDE"] });
});

test("manual finishing validates the instant without changing plan targets", async () => {
  const { screen, routes, requests } = openDryer({ sessions: [running] });
  await click(screen, "View session");
  await click(await dialog(screen, "Drying session"), "Finish session");
  const finish = await dialog(screen, "Finish this session?");
  enter(finish, "Finished", "2999-01-01T00:00");
  await click(finish, "Finish session");
  expect((await finish.findByRole("alert")).getAttribute("data-error")).toBe("finish");
  expect(requests).toEqual([]);
  const ended = new Date(Date.now() - 5000);
  const value = new Date(ended.getTime() - ended.getTimezoneOffset() * 60000).toISOString().slice(0, 19);
  enter(finish, "Finished", value);
  routes.set(`POST ${finishPath}`, status(204));
  await click(finish, "Finish session");
  await closed(screen);
  expect(requests.at(-1)?.body).toEqual({ revision: running.revision, finished_at: local(value) });
});

test("an overrun is only a reminder, including after a power interruption", async () => {
  const { screen, requests } = openDryer({
    sessions: [{ ...running, target_seconds: 1, power_interrupted: true }],
  });
  await click(screen, "View session");
  const details = await dialog(screen, "Drying session");
  expect(await details.findByRole("status")).toBeTruthy();
  expect(details.getByRole("alert").getAttribute("data-error")).toBe("power_interrupted");
  expect(details.getByRole("button", { name: "Finish session" })).toHaveProperty("disabled", false);
  expect(requests).toEqual([]);
});

test("automatic standby replaces a pending finish with completed facts and correction access", async () => {
  const { screen, changed, routes, requests } = openDryer({ sessions: [running] });
  await click(screen, "View session");
  await click(await dialog(screen, "Drying session"), "Finish session");
  await dialog(screen, "Finish this session?");
  routes.set(
    `GET ${AUTOMATIC}`,
    json({ ...dryer, sessions: [{ ...session, ...targets, peak_temperature_celsius: 47 }] }),
  );
  changed();
  const details = await dialog(screen, "Drying session");
  expect(details.queryByRole("button", { name: "Finish session" })).toBeNull();
  expect(details.getByText("47 °C · Linked temperature sensor")).toBeTruthy();
  await click(details, "Correct session");
  expect((await dialog(screen, "Correct session")).getByText("55 °C for 1 h 30 min")).toBeTruthy();
  expect(requests).toEqual([]);
});

test("Guests can monitor assisted sessions without controls", async () => {
  const { screen } = openDryer({ sessions: [running] }, "guest");
  await click(screen, "View session");
  const details = await dialog(screen, "Drying session");
  expect(details.queryByRole("button", { name: "Finish session" })).toBeNull();
  expect(screen.queryByRole("button", { name: /plan/i })).toBeNull();
});
