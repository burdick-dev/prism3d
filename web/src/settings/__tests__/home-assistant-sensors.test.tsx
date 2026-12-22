import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-admin";
import { Settings } from "../settings";
import { devicesPath, homeAssistantApi, source, sourceId, url } from "./home-assistant-fixtures";

const devices = [
  {
    id: "cube",
    name: "Cube shelf monitor",
    area: "Workshop",
    entities: [
      { id: "cube-humidity", name: "Cube shelf humidity", kind: "humidity", state: "41", unit: "% RH" },
      { id: "cube-temperature", name: "Cube shelf temperature", kind: "temperature", state: "22", unit: "°C" },
      { id: "cube-power", name: "Cube shelf power", kind: "power", state: "0", unit: "W" },
    ],
  },
  {
    id: "top",
    name: "Top shelf monitor",
    area: "Storage room",
    entities: [{ id: "top-temperature", name: "Top shelf temperature", kind: "temperature", state: "19", unit: "°C" }],
  },
  {
    id: "plug",
    name: "H2D smart plug",
    area: null,
    entities: [
      { id: "plug-state", name: "H2D outlet", kind: "plug_state", state: "off", unit: null },
      { id: "live-power", name: "H2D power", kind: "power", state: "186", unit: "W" },
      { id: "total-energy", name: "H2D total energy", kind: "energy", state: "38.62", unit: "kWh" },
    ],
  },
];

async function openSensors() {
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Add sensor" }));
  return { user, dialog: within(await screen.findByRole("dialog")) };
}

test("place discovery includes dryer meters and matches devices by name or area", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${devicesPath}`, { body: { devices, source, source_id: sourceId } });
  const { user, dialog } = await openSensors();
  await user.click(dialog.getByRole("button", { name: "Place sensor" }));
  const search = dialog.getByRole("searchbox", { name: "Search devices" });
  expect(await dialog.findByRole("button", { name: /Cube shelf monitor/ })).toBeTruthy();
  expect(dialog.getByRole("button", { name: /H2D smart plug.*Live power, Cumulative energy/ })).toBeTruthy();
  expect(dialog.queryByText(/Plug state/)).toBeNull();
  await user.type(search, "SHELF");
  expect(dialog.getByText("2 compatible devices")).toBeTruthy();
  await user.clear(search);
  await user.type(search, "Storage room");
  expect(dialog.getByRole("button", { name: /Top shelf monitor/ })).toBeTruthy();
  expect(dialog.queryByRole("button", { name: /Cube shelf monitor/ })).toBeNull();
  await user.type(search, " elsewhere");
  expect(dialog.getByText(/no matching devices/i)).toBeTruthy();
});

test("a selected device offers only its entities for each climate role", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${devicesPath}`, { body: { devices, source, source_id: sourceId } });
  const { user, dialog } = await openSensors();
  await user.click(dialog.getByRole("button", { name: "Place sensor" }));
  await user.click(await dialog.findByRole("button", { name: /Cube shelf monitor/ }));
  const humidity = within(dialog.getByRole("combobox", { name: /Humidity/ }));
  const temperature = within(dialog.getByRole("combobox", { name: /Temperature/ }));
  expect(humidity.getAllByRole("option").map((option) => option.textContent)).toEqual([
    "None",
    "Cube shelf humidity · 41 % RH",
  ]);
  expect(temperature.getAllByRole("option").map((option) => option.textContent)).toEqual([
    "None",
    "Cube shelf temperature · 22 °C",
  ]);
  await user.selectOptions(dialog.getByRole("combobox", { name: /Humidity/ }), "cube-humidity");
  expect(dialog.getByText("41 % RH")).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Add sensor" }) as HTMLButtonElement).disabled).toBe(true);
  await user.click(dialog.getByRole("button", { name: "Change device" }));
  await user.click(await dialog.findByRole("button", { name: /Top shelf monitor/ }));
  expect(dialog.queryByText("41 % RH")).toBeNull();
  expect(dialog.getByText(/no humidity entities/i)).toBeTruthy();
});

test("power setup keeps plug state, live power, and cumulative energy in separate roles", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${devicesPath}`, { body: { devices, source, source_id: sourceId } });
  const { user, dialog } = await openSensors();
  await user.click(dialog.getByRole("button", { name: "Power meter / smart plug" }));
  await user.click(await dialog.findByRole("button", { name: /H2D smart plug/ }));
  const plug = dialog.getByRole("combobox", { name: /Plug state/ });
  const power = dialog.getByRole("combobox", { name: /Live power/ });
  const energy = dialog.getByRole("combobox", { name: /Cumulative energy/ });
  expect(dialog.getByText(/plug switch.*manual on\/off.*printer card/i)).toBeTruthy();
  await user.selectOptions(plug, "plug-state");
  await user.selectOptions(power, "live-power");
  await user.selectOptions(energy, "total-energy");
  expect(dialog.getByText("Off")).toBeTruthy();
  expect(dialog.getByText("186 W")).toBeTruthy();
  expect(dialog.getByText("38.62 kWh")).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText("H2D smart plug")).toBeNull();
});

test("a discovery failure is shown separately from an empty device list and can be retried", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${devicesPath}`, { status: 502, body: { error: "Home Assistant is unreachable." } });
  const { user, dialog } = await openSensors();
  expect((await dialog.findByRole("alert")).textContent).toBe("Home Assistant is unreachable.");
  api.route(`GET ${devicesPath}`, { body: { devices: [], source, source_id: sourceId } });
  await user.click(dialog.getByRole("button", { name: "Retry" }));
  expect(await dialog.findByText(/no compatible devices/i)).toBeTruthy();
  expect(dialog.queryByRole("alert")).toBeNull();
});
