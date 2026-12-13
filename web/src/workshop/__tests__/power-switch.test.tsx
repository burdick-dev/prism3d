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

test("power readings are at the bottom of the printer card", async () => {
  const api = workshop([printer({ status: "connected", job_state: "printing", nozzle_temp: 215, bed_temp: 60 })]);
  api.route(readingsPath, plug("on"));
  render(<WorkshopScreen />);
  const power = await screen.findByRole("region", { name: "Power readings" });
  expect(screen.getByRole("article").lastElementChild === power).toBe(true);
});

test("turning a printer off requires confirmation and shows the refreshed plug state", async () => {
  const api = workshop([printer({ status: "connected", job_state: "standby" })]);
  api.route(readingsPath, plug("on"));
  api.route(`POST ${switchPath}`, () => {
    api.route(readingsPath, plug("off"));
    return { status: 204 };
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  const power = within(await screen.findByRole("region", { name: "Power readings" }));

  await user.click(await power.findByRole("button", { name: "Turn power off" }));
  expect(api.sent("POST", switchPath)).toHaveLength(0);
  const confirmation = within(screen.getByRole("alertdialog"));
  expect(confirmation.getByText(/cooled/i)).toBeTruthy();
  await user.click(confirmation.getByRole("button", { name: "Turn power off" }));

  expect(await power.findByText("Off")).toBeTruthy();
  expect(api.sent("POST", switchPath)[0].body).toEqual({ state: "off", revision });
});

test("an offline printer can be turned on from a live off switch", async () => {
  const api = workshop([printer({ status: "unavailable" })]);
  api.route(readingsPath, plug("off"));
  api.route(`POST ${switchPath}`, { status: 503, body: { error: "Home Assistant could not switch the plug." } });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Turn power on" }));
  expect((await screen.findByRole("alert")).textContent).toBe("Home Assistant could not switch the plug.");
  expect(screen.getByText("Off")).toBeTruthy();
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
  await user.click(await screen.findByRole("button", { name: "Turn power on" }));
  await waitFor(() => expect(api.sent("GET", "/api/home-assistant/power/readings")).toHaveLength(2));
  const power = within(screen.getByRole("region", { name: "Power readings" }));
  expect(power.getByText("Off")).toBeTruthy();
  expect(power.queryByText("On")).toBeNull();
  expect(api.sent("POST", switchPath)).toHaveLength(1);
  await act(async () => pending.resolve(plug("on")));
  expect(await power.findByText("On")).toBeTruthy();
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
  await user.click(await screen.findByRole("button", { name: "Turn power on" }));
  const power = within(screen.getByRole("region", { name: "Power readings" }));
  await waitFor(() => expect(power.getAllByText("Unavailable")).toHaveLength(2));
  expect(power.queryByRole("button", { name: /^Turn power / })).toBeNull();
  expect(power.getByRole("alert").textContent).toBe(error);
});

test.each(["printing", "paused"] as const)("does not offer to cut power while %s", async (job_state) => {
  const api = workshop([printer({ status: "connected", job_state })]);
  api.route(readingsPath, plug("on"));
  render(<WorkshopScreen />);
  const power = within(await screen.findByRole("region", { name: "Power readings" }));
  expect(power.getByText("On")).toBeTruthy();
  expect(power.queryByRole("button", { name: "Turn power off" })).toBeNull();
});

test("a Bambu printer can be powered on, but not off from an idle report", async () => {
  const api = workshop([printer({ model: x1cModel, status: "connected", job_state: "standby" })]);
  api.route(readingsPath, plug("off"));
  api.route(`POST ${switchPath}`, () => {
    api.route(readingsPath, plug("on"));
    return { status: 204 };
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  const power = within(await screen.findByRole("region", { name: "Power readings" }));
  await user.click(power.getByRole("button", { name: "Turn power on" }));
  expect(await power.findByText("On")).toBeTruthy();
  expect(power.queryByRole("button", { name: "Turn power off" })).toBeNull();
  expect(power.getByText(/can’t verify when bambu manual motion has stopped/i)).toBeTruthy();
});

test("reports an unavailable switch without offering a power command", async () => {
  const api = workshop();
  api.route(readingsPath, plug("unavailable"));
  render(<WorkshopScreen />);
  const power = within(await screen.findByRole("region", { name: "Power readings" }));
  expect(power.getByText("Unavailable")).toBeTruthy();
  expect(power.queryByRole("button", { name: /^Turn power / })).toBeNull();
});
