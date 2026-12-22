import { expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { render as member } from "../../__tests__/as-member";
import { nth } from "../../__tests__/items";
import { WorkshopScreen } from "../screen";
import { printer, x1cModel } from "./fixtures";
import { workshop } from "./workshop-api";

const readingsPath = "GET /api/home-assistant/power/readings";
const switchPath = "/api/home-assistant/power/1/switch";
const revision = "adc27e71-032c-4aa0-8ec0-7718bb715625";

function plug(state: string, bindingRevision: string | null = revision) {
  return {
    body: {
      readings: [
        {
          printer_id: "1",
          revision: bindingRevision,
          plug_state: { state, unit: null },
          power: { state: "9", unit: "W" },
        },
      ],
    },
  };
}

const switchName = "Plug power for U1";

test("Members see live power and idle controls but cannot switch a bound outlet", async () => {
  const api = workshop([printer({ light_on: true })]);
  api.route(readingsPath, plug("on"));
  member(<WorkshopScreen />);
  await screen.findByText("9 W");
  expect(screen.getByText("Power: on")).toBeTruthy();
  expect(screen.queryByRole("switch", { name: switchName })).toBeNull();
  expect(screen.getByRole("switch", { name: "Light on U1" })).toBeTruthy();
});

test("wattage and the plug switch share the light control's row", async () => {
  const api = workshop([printer({ light_on: true })]);
  api.route(readingsPath, plug("on"));
  render(<WorkshopScreen />);
  const devices = within(await screen.findByRole("group", { name: "Device controls" }));
  expect(await devices.findByText("9 W")).toBeTruthy();
  const power = devices.getByRole("switch", { name: switchName, checked: true });
  expect(within(power).getByText("Power: on")).toBeTruthy();
  expect(devices.getByRole("switch", { name: "Light on U1", checked: true })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Power readings" })).toBeNull();
});

test.each(["printing", "paused"] as const)(
  "can cut power immediately while %s after confirmation",
  async (job_state) => {
    const api = workshop([printer({ status: "connected", job_state, nozzle_temp: 215 })]);
    api.route(readingsPath, plug("on"));
    api.route(`POST ${switchPath}`, () => {
      api.route(readingsPath, plug("off"));
      return { status: 204 };
    });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("switch", { name: switchName, checked: true }));
    expect(api.sent("POST", switchPath)).toHaveLength(0);
    const confirmation = within(screen.getByRole("alertdialog"));
    expect(confirmation.getByText(/without waiting for the printer to stop or cool/i)).toBeTruthy();
    await user.click(confirmation.getByRole("button", { name: "Turn power off" }));

    const power = await screen.findByRole("switch", { name: switchName, checked: false });
    expect(document.activeElement === power).toBe(true);
    expect(within(power).getByText("Power: off")).toBeTruthy();
    expect(screen.queryByText("9 W")).toBeNull();
    expect(nth(api.sent("POST", switchPath), 0).body).toEqual({ state: "off", revision });
  },
);

test("cancelling a power cut leaves the plug on", async () => {
  const api = workshop();
  api.route(readingsPath, plug("on"));
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("switch", { name: switchName, checked: true }));
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(document.activeElement === screen.getByRole("switch", { name: switchName, checked: true })).toBe(true);
  expect(api.sent("POST", switchPath)).toHaveLength(0);
});

test("dismisses the confirmation if a fresh reading reports the plug is already off", async () => {
  jest.useFakeTimers();
  try {
    const api = workshop();
    api.route(readingsPath, plug("on"));
    const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
    render(<WorkshopScreen />);
    await act(async () => {});
    await user.click(screen.getByRole("switch", { name: switchName, checked: true }));
    expect(screen.getByRole("alertdialog")).toBeTruthy();

    api.route(readingsPath, plug("off"));
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(Boolean(screen.queryByRole("alertdialog"))).toBe(false);
    expect(document.activeElement === screen.getByRole("switch", { name: switchName, checked: false })).toBe(true);
    expect(api.sent("POST", switchPath)).toHaveLength(0);
  } finally {
    jest.useRealTimers();
  }
});

test("a switch linked to several printers keeps its reported state when the command is refused", async () => {
  const error =
    "This power switch is linked to more than one printer. It can show readings but cannot be controlled here.";
  const api = workshop([printer({ status: "unavailable" })]);
  api.route(readingsPath, plug("off"));
  api.route(`POST ${switchPath}`, { status: 409, body: { error } });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("switch", { name: switchName, checked: false }));
  expect((await screen.findByRole("alert")).textContent).toBe(error);
  const power = screen.getByRole("switch", { name: switchName, checked: false });
  expect(within(power).getByText("Power: off")).toBeTruthy();
  expect(screen.queryByText("9 W")).toBeNull();
  expect(nth(api.sent("POST", switchPath), 0).body).toEqual({ state: "on", revision });
});

test("an accepted command does not change the displayed plug state before a reading confirms it", async () => {
  const api = workshop([printer({ status: "unavailable" })]);
  const pending = Promise.withResolvers<ReturnType<typeof plug>>();
  api.route(readingsPath, plug("off"));
  api.route(`POST ${switchPath}`, () => {
    api.route(readingsPath, () => pending.promise);
    return { status: 204 };
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("switch", { name: switchName, checked: false }));
  await waitFor(() => expect(api.sent("GET", "/api/home-assistant/power/readings")).toHaveLength(2));
  expect(screen.getByRole("switch", { name: switchName, checked: false })).toBeTruthy();
  expect(screen.queryByRole("switch", { name: switchName, checked: true })).toBeNull();
  expect(api.sent("POST", switchPath)).toHaveLength(1);
  await act(async () => pending.resolve(plug("on")));
  const power = await screen.findByRole("switch", { name: switchName, checked: true });
  expect(within(power).getByText("Power: on")).toBeTruthy();
  expect(screen.getByText("9 W")).toBeTruthy();
});

test("shows Turning on without changing the switch state while the command is pending", async () => {
  const api = workshop();
  const command = Promise.withResolvers<{ status: number }>();
  api.route(readingsPath, plug("off"));
  api.route(`POST ${switchPath}`, () => command.promise);
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  const power = await screen.findByRole("switch", { name: switchName, checked: false });
  await user.click(power);
  expect(
    within(screen.getByRole("switch", { name: switchName, checked: false, busy: true })).getByText("Turning on…"),
  ).toBeTruthy();
  await user.click(power);
  expect(api.sent("POST", switchPath)).toHaveLength(1);
  await act(async () => command.resolve({ status: 204 }));
  expect(within(screen.getByRole("switch", { name: switchName, checked: false })).getByText("Power: off")).toBeTruthy();
});

test("a revised binding cannot submit another command while the first one is pending", async () => {
  jest.useFakeTimers();
  try {
    const rebound = "0648bfe0-0dc1-49af-8038-fc580bd64d52";
    const api = workshop();
    const command = Promise.withResolvers<{ status: number }>();
    api.route(readingsPath, plug("off"));
    api.route(`POST ${switchPath}`, () => command.promise);
    const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
    render(<WorkshopScreen />);
    await act(async () => {});
    await user.click(screen.getByRole("switch", { name: switchName, checked: false }));

    api.route(readingsPath, plug("on", rebound));
    await act(async () => jest.advanceTimersByTime(10_000));
    const power = screen.getByRole("switch", { name: switchName, checked: true });
    expect(within(power).getByText("Turning on…")).toBeTruthy();
    await user.click(power);
    expect(screen.queryByRole("alertdialog")).toBeNull();

    await act(async () => command.resolve({ status: 204 }));
    expect(within(power).getByText("Power: on")).toBeTruthy();
    api.route(`POST ${switchPath}`, () => {
      api.route(readingsPath, plug("off", rebound));
      return { status: 204 };
    });
    await user.click(power);
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Turn power off" }));
    await act(async () => {});
    expect(screen.getByRole("switch", { name: switchName, checked: false })).toBeTruthy();
    expect(api.sent("POST", switchPath).map(({ body }) => body)).toEqual([
      { state: "on", revision },
      { state: "off", revision: rebound },
    ]);
  } finally {
    jest.useRealTimers();
  }
});

test("shows Turning off in the confirmation until the command completes", async () => {
  const api = workshop();
  const command = Promise.withResolvers<{ status: number }>();
  api.route(readingsPath, plug("on"));
  api.route(`POST ${switchPath}`, () => command.promise);
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("switch", { name: switchName, checked: true }));
  const confirmation = within(screen.getByRole("alertdialog"));
  await user.click(confirmation.getByRole("button", { name: "Turn power off" }));
  await user.click(confirmation.getByRole("button", { name: "Cancel" }));
  const pending = within(screen.getByRole("alertdialog"));
  expect(pending.getByRole("button", { name: "Turning off…" })).toHaveProperty("disabled", true);
  await act(async () => command.resolve({ status: 204 }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.getByRole("switch", { name: switchName, checked: true })).toBeTruthy();
});

test("an unconfirmed power cut warns, restores focus, and waits for a new confirmation before retrying", async () => {
  const api = workshop();
  api.route(readingsPath, plug("on"));
  api.route(`POST ${switchPath}`, () => {
    throw new TypeError("network unavailable");
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  const power = await screen.findByRole("switch", { name: switchName, checked: true });
  await user.click(power);
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Turn power off" }));

  expect((await screen.findByRole("alert")).textContent).toMatch(/could not confirm.*check the plug/i);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(document.activeElement === power).toBe(true);
  expect(screen.getByRole("switch", { name: switchName, checked: true, busy: false })).toBe(power);
  await user.keyboard("{Enter}");
  expect(screen.getByRole("alertdialog")).toBeTruthy();
  expect(api.sent("POST", switchPath)).toHaveLength(1);
});

test("keeps the command warning when the refresh fails and hides the unavailable switch action", async () => {
  const api = workshop([printer({ status: "unavailable" })]);
  const error = "Home Assistant did not confirm the command. Check the switch state before trying again.";
  api.route(readingsPath, plug("off"));
  api.route(`POST ${switchPath}`, () => {
    api.route(readingsPath, { status: 503 });
    return { status: 503, body: { error } };
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("switch", { name: switchName, checked: false }));
  expect(await screen.findByText("Plug unavailable")).toBeTruthy();
  expect(screen.queryByText("Power unavailable")).toBeNull();
  expect(screen.queryByRole("switch", { name: switchName })).toBeNull();
  expect(screen.getByRole("alert").textContent).toBe(error);
});

test("a reachable plug can cut power even when its Bambu printer is offline", async () => {
  const api = workshop([printer({ model: x1cModel, status: "unavailable" })]);
  api.route(readingsPath, plug("on"));
  api.route(`POST ${switchPath}`, () => {
    api.route(readingsPath, plug("off"));
    return { status: 204 };
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("switch", { name: switchName, checked: true }));
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Turn power off" }));
  expect(await screen.findByRole("switch", { name: switchName, checked: false })).toBeTruthy();
  expect(nth(api.sent("POST", switchPath), 0).body).toEqual({ state: "off", revision });
});

test("reports an unavailable switch without offering a power command", async () => {
  const api = workshop();
  api.route(readingsPath, plug("unavailable"));
  render(<WorkshopScreen />);
  expect(await screen.findByText("Plug unavailable")).toBeTruthy();
  expect(screen.queryByText(/\d W|^[—–-]$/)).toBeNull();
  expect(screen.queryByRole("switch", { name: switchName })).toBeNull();
});
