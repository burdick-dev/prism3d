import { expect, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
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

test("wattage and the plug switch share the light control's row", async () => {
  const api = workshop([printer({ light_on: true })]);
  api.route(readingsPath, plug("on"));
  render(<WorkshopScreen />);
  const devices = within(await screen.findByRole("group", { name: "Device controls" }));
  expect(await devices.findByText("9 W")).toBeTruthy();
  expect(devices.getByRole("switch", { name: switchName, checked: true })).toBeTruthy();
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

    expect(await screen.findByRole("switch", { name: switchName, checked: false })).toBeTruthy();
    expect(api.sent("POST", switchPath)[0].body).toEqual({ state: "off", revision });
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
  expect(screen.getByRole("switch", { name: switchName, checked: true })).toBeTruthy();
  expect(api.sent("POST", switchPath)).toHaveLength(0);
});

test("an offline printer can be turned on from a live off switch", async () => {
  const api = workshop([printer({ status: "unavailable" })]);
  api.route(readingsPath, plug("off"));
  api.route(`POST ${switchPath}`, { status: 503, body: { error: "Home Assistant could not switch the plug." } });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("switch", { name: switchName, checked: false }));
  expect((await screen.findByRole("alert")).textContent).toBe("Home Assistant could not switch the plug.");
  expect(screen.getByRole("switch", { name: switchName, checked: false })).toBeTruthy();
  expect(api.sent("POST", switchPath)[0].body).toEqual({ state: "on", revision });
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
  expect(await screen.findByRole("switch", { name: switchName, checked: true })).toBeTruthy();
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
  expect(await screen.findByText("Power unavailable")).toBeTruthy();
  expect(screen.getByText("Plug unavailable")).toBeTruthy();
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
  expect(api.sent("POST", switchPath)[0].body).toEqual({ state: "off", revision });
});

test("reports an unavailable switch without offering a power command", async () => {
  const api = workshop();
  api.route(readingsPath, plug("unavailable"));
  render(<WorkshopScreen />);
  expect(await screen.findByText("Plug unavailable")).toBeTruthy();
  expect(screen.getByText("9 W")).toBeTruthy();
  expect(screen.queryByRole("switch", { name: switchName })).toBeNull();
});
