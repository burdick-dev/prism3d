import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import {
  button,
  climatePath,
  connectionPath,
  empty,
  field,
  mount,
  noContent,
  powerPath,
  provider,
  saved,
} from "./fixtures";

const source = { source: `${provider}/ha`, source_id: "generation-one" };
const plug = {
  id: "plug",
  name: "Smart plug",
  area: "Bench",
  entities: [
    { id: "switch.plug", name: "Outlet", kind: "plug_state", state: "on", unit: null },
    { id: "sensor.watts", name: "Watts", kind: "power", state: "11", unit: "W" },
  ],
};
const weather = {
  id: "weather",
  name: "Weather station",
  area: "Storage",
  entities: [
    { id: "sensor.humidity", name: "Humidity", kind: "humidity", state: "43", unit: "%" },
    { id: "sensor.temperature", name: "Temperature", kind: "temperature", state: "20", unit: "°C" },
    { id: "sensor.dryer_power", name: "Meter", kind: "power", state: "14", unit: "W" },
  ],
};
const climate = {
  ...source,
  place: "SHELF",
  revision: "climate-rev",
  device_id: weather.id,
  device_name: weather.name,
  entities: { humidity: "sensor.humidity" },
};

function connected(options?: Parameters<typeof mount>[0]) {
  const api = mount(options);
  api.json(connectionPath, saved);
  api.json(powerPath, { bindings: [] });
  api.json(climatePath, { bindings: [] });
  api.json("/api/printers", [{ id: "printer-1", name: "Prism printer" }]);
  api.json("/api/filament/places", {
    places: [
      { code: "SHELF", name: "Shelf", kind: "shelf" },
      { code: "DRYER", name: "Dryer", kind: "dryer" },
      { code: "AMS", name: "AMS", kind: "ams" },
      { code: "ROOM", name: "Room", kind: "room" },
    ],
  });
  api.json(`${connectionPath}/devices`, { ...source, devices: [plug, weather] });
  return api;
}

async function addSensor(api: ReturnType<typeof mount>) {
  const sensors = within(await api.page.findByRole("region", { name: "Sensors" }));
  fireEvent.click(sensors.getByRole("button", { name: "Add sensor" }));
  const modal = await api.page.findByRole("dialog", { name: "Find a Home Assistant device" });
  return within(modal);
}

test("the one Sensors card links a printer reading without treating a meter as a plug switch", async () => {
  const api = connected();
  const { page } = api;
  const add = await addSensor(api);
  expect(page.getAllByRole("region", { name: "Sensors" })).toHaveLength(1);
  expect(add.getByRole("button", { name: "Power meter / smart plug", pressed: true })).toBeDefined();
  fireEvent.input(await add.findByLabelText("Search devices"), { target: { value: "Bench" } });
  fireEvent.click(await add.findByRole("button", { name: /^Smart plug/ }));
  const link = await add.findByRole("combobox", { name: "Link to printer" });
  const watts = add.getByRole("combobox", { name: "Live power · optional" });
  fireEvent.change(link, { target: { value: "printer-1" } });
  fireEvent.change(watts, { target: { value: "sensor.watts" } });
  const assignment = { device_id: plug.id, source: source.source, entities: { power: "sensor.watts" } };
  api.reply("PUT", `${powerPath}/printer-1`, () => {
    const linked = { ...assignment, printer_id: "printer-1", device_name: plug.name, revision: "power-rev" };
    api.json(powerPath, { bindings: [linked] });
    return Response.json(linked);
  });
  await waitFor(() => expect(button(add.getByRole("button", { name: "Add sensor" })).disabled).toBe(false));
  fireEvent.click(add.getByRole("button", { name: "Add sensor" }));
  await page.findByRole("button", { name: "Edit Smart plug for Prism printer" });
  await waitFor(() => expect(page.queryByRole("dialog") === null).toBe(true));
  expect(api.requests.find(({ method }) => method === "PUT")?.body).toEqual(assignment);
  expect(api.unmatched).toEqual([]);
});

test("Filament-only sensor editing uses the owning namespace, source generation, and conditional revision", async () => {
  const api = connected({ installed: [{ id: "filament", settingsSections: [] }], standaloneFilament: true });
  api.json(climatePath, { bindings: [climate] });
  const { page } = api;
  fireEvent.click(await page.findByRole("button", { name: "Edit Weather station for Shelf" }));
  const edit = within(await page.findByRole("dialog", { name: "Edit sensor" }));
  const humidity = await edit.findByRole("combobox", { name: "Humidity · optional" });
  expect(field(humidity).value).toBe("sensor.humidity");
  expect(edit.queryByRole("combobox", { name: "Live power · optional" }) === null).toBe(true);
  fireEvent.change(edit.getByRole("combobox", { name: "Temperature · optional" }), {
    target: { value: "sensor.temperature" },
  });
  const entities = { humidity: "sensor.humidity", temperature: "sensor.temperature" };
  await waitFor(() => expect(edit.getAllByRole("status")).toHaveLength(2));
  const updated = { ...climate, entities, revision: "next-climate-rev" };
  api.reply("PUT", `${climatePath}/SHELF`, () => {
    api.json(climatePath, { bindings: [updated] });
    return Response.json(updated);
  });
  fireEvent.click(edit.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(page.queryByRole("dialog") === null).toBe(true));
  expect(api.requests.find(({ method }) => method === "PUT")).toEqual({
    method: "PUT",
    path: `${climatePath}/SHELF`,
    query: "?revision=climate-rev",
    body: { ...source, device_id: weather.id, device_name: weather.name, entities },
  });
  expect(api.requests.some(({ path }) => path === powerPath || path === "/api/printers")).toBe(false);
});

test("a dormant climate link can be unlinked without configuration, but cannot be edited", async () => {
  const api = connected();
  api.json(connectionPath, empty);
  api.json(climatePath, { bindings: [climate] });
  const { page } = api;
  api.reply("DELETE", `${climatePath}/SHELF`, () => {
    api.json(climatePath, { bindings: [] });
    return noContent();
  });
  fireEvent.click(await page.findByRole("button", { name: "Remove Weather station from Shelf" }));
  const confirm = within(await page.findByRole("alertdialog", { name: "Remove sensor?" }));
  expect(page.queryByRole("button", { name: /^Edit Weather station/ }) === null).toBe(true);
  expect(api.requests.some(({ method }) => method === "DELETE")).toBe(false);
  fireEvent.click(confirm.getByRole("button", { name: "Remove sensor" }));
  await waitFor(() => expect(page.queryByRole("region", { name: "Sensors" }) === null).toBe(true));
  expect(api.requests.find(({ method }) => method === "DELETE")?.query).toBe("?revision=climate-rev");
  expect(api.requests.some(({ path }) => path === powerPath || path === `${connectionPath}/devices`)).toBe(false);
});

test("an old climate binding cannot be edited against a new source with the same device ID", async () => {
  const api = connected();
  api.json(climatePath, { bindings: [climate] });
  api.json(`${connectionPath}/devices`, { ...source, source_id: "generation-two", devices: [weather] });
  fireEvent.click(await api.page.findByRole("button", { name: "Edit Weather station for Shelf" }));
  const edit = within(await api.page.findByRole("dialog", { name: "Edit sensor" }));
  expect((await edit.findByRole("alert")).getAttribute("data-error")).toBe("different_source");
  expect(edit.queryByRole("button", { name: "Save changes" }) === null).toBe(true);
});

test("a saved connection without either owner does not offer sensors or query an owner", async () => {
  const api = connected({ installed: [] });
  await api.page.findByRole("button", { name: "Test connection" });
  expect(api.page.queryByRole("region", { name: "Sensors" }) === null).toBe(true);
  expect(api.requests.map(({ path }) => path)).toEqual([connectionPath]);
});

test("leaving General suspends the sensor dialog and returning keeps its discovery search", async () => {
  const api = connected();
  const add = await addSensor(api);
  fireEvent.input(await add.findByLabelText("Search devices"), { target: { value: "Bench" } });
  const modal = api.page.getByRole("dialog", { name: "Find a Home Assistant device" });
  api.element.settings = { ...api.context, visible: false };
  await waitFor(() => expect(modal.hasAttribute("open")).toBe(false));
  api.element.settings = api.context;
  await waitFor(() => expect(modal.hasAttribute("open")).toBe(true));
  expect(field(add.getByLabelText("Search devices")).value).toBe("Bench");
});
