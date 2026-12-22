import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-admin";
import { nth } from "../../__tests__/items";
import { Settings } from "../settings";
import {
  climatePath,
  connectionPath,
  devicesPath,
  homeAssistantApi,
  powerPath,
  revision,
  source,
  sourceId,
  testPath,
  url,
} from "./home-assistant-fixtures";

const plug = {
  id: "plug",
  name: "Smart plug",
  area: null,
  entities: [
    { id: "sensor.plug_power", name: "Watts", kind: "power", state: "186", unit: "W" },
    { id: "sensor.plug_energy", name: "Energy", kind: "energy", state: "2", unit: "kWh" },
  ],
};
const monitor = {
  id: "climate",
  name: "Climate monitor",
  area: "Workshop",
  entities: [
    { id: "sensor.humidity", name: "Humidity", kind: "humidity", state: "45", unit: "%" },
    { id: "sensor.temperature", name: "Temperature", kind: "temperature", state: "22", unit: "°C" },
  ],
};
const printer = { id: "printer-1", name: "Prism printer" };
const place = { id: "SH2", name: "Cube shelf", kind: "shelf" };
const savedPower = {
  printer_id: printer.id,
  revision: "a66e5083-870b-46fe-8409-35c84bcb0610",
  device_id: plug.id,
  device_name: plug.name,
  entities: { plug_state: null, power: "sensor.plug_power" },
};
const savedClimate = {
  place: place.id,
  revision: "7646da72-d488-4d79-a834-42ffa511dc1a",
  device_id: monitor.id,
  device_name: monitor.name,
  source,
  source_id: sourceId,
  entities: { humidity: "sensor.humidity", temperature: null },
};

function setupApi() {
  const api = homeAssistantApi(url);
  api.route(`GET ${devicesPath}`, { body: { devices: [plug, monitor], source, source_id: sourceId } });
  api.route("GET /api/printers", { body: [printer] });
  api.route("GET /api/filament/places", {
    body: {
      places: [
        { code: place.id, name: place.name, kind: place.kind },
        { code: "CB2", name: "Dry cabinet", kind: "cabinet" },
        { code: "AM2", name: "Workshop AMS A", kind: "ams" },
        { code: "EX2", name: "External left", kind: "external" },
        { code: "BX2", name: "Sealed bin", kind: "box" },
        { code: "DR2", name: "Spool dryer", kind: "dryer" },
        { code: "PR2", name: printer.name, kind: "printer" },
        { code: "UU2", name: "Used up", kind: "used" },
      ],
      not_placed: [],
    },
  });
  return api;
}

async function begin(type: "power" | "climate") {
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Add sensor" }));
  const dialog = within(await screen.findByRole("dialog"));
  if (type === "climate") await user.click(dialog.getByRole("button", { name: "Place sensor" }));
  await user.click(await dialog.findByRole("button", { name: type === "climate" ? /Climate monitor/ : /Smart plug/ }));
  return { user, dialog };
}

test("saving a power sensor requires a reading and a printer and lists the saved binding", async () => {
  const api = setupApi();
  api.route(`PUT ${powerPath}/${printer.id}`, { body: savedPower });
  const { user, dialog } = await begin("power");
  const save = dialog.getByRole("button", { name: "Add sensor" }) as HTMLButtonElement;
  const printerSelect = await dialog.findByRole("combobox", { name: "Link to printer" });
  await user.selectOptions(printerSelect, printer.id);
  expect(save.disabled).toBe(true);
  await user.selectOptions(dialog.getByRole("combobox", { name: /Live power/ }), "sensor.plug_power");
  await user.click(save);
  expect(await screen.findByText("Smart plug")).toBeTruthy();
  expect(screen.getByText(/Prism printer · Live power/)).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(nth(api.sent("PUT", `${powerPath}/${printer.id}`), 0).body).toEqual({
    device_id: "plug",
    source,
    entities: { power: "sensor.plug_power" },
  });
});

test("a climate sensor can link to physical storage and holders, not unsupported place kinds", async () => {
  const api = setupApi();
  api.route(`PUT ${climatePath}/${place.id}`, { body: savedClimate });
  const { user, dialog } = await begin("climate");
  const destination = await dialog.findByRole("combobox", { name: "Link to place" });
  expect(
    within(destination)
      .getAllByRole("option")
      .map((option) => option.textContent),
  ).toEqual(["Choose a place", "Cube shelf", "Dry cabinet", "Workshop AMS A", "External left", "Spool dryer"]);
  await user.selectOptions(dialog.getByRole("combobox", { name: /Humidity/ }), "sensor.humidity");
  await user.selectOptions(destination, place.id);
  await user.click(dialog.getByRole("button", { name: "Add sensor" }));
  expect(await screen.findByText(/Cube shelf · Humidity/)).toBeTruthy();
  expect(nth(api.sent("PUT", `${climatePath}/${place.id}`), 0).body).toEqual({
    device_id: "climate",
    device_name: "Climate monitor",
    source,
    source_id: sourceId,
    entities: { humidity: "sensor.humidity" },
  });
});

test("an already-bound printer is not available for replacement from Add sensor", async () => {
  const api = setupApi();
  api.route(`GET ${powerPath}`, { body: { bindings: [savedPower] } });
  const { dialog } = await begin("power");
  const target = await dialog.findByRole("option", { name: "Prism printer (already linked)" });
  expect((target as HTMLOptionElement).disabled).toBe(true);
  expect(dialog.getByText(/remove the existing sensor/i)).toBeTruthy();
});

async function edit(name: string) {
  const user = userEvent.setup();
  render(<Settings />);
  const opener = await screen.findByRole("button", { name });
  await user.click(opener);
  return { user, opener, dialog: within(await screen.findByRole("dialog", { name: "Edit sensor" })) };
}

test.each([
  {
    type: "power",
    path: powerPath,
    target: printer,
    saved: savedPower,
    oldLabel: "Live power",
    oldId: "sensor.plug_power",
    newLabel: "Cumulative energy",
    newId: "sensor.plug_energy",
    assignment: { energy: "sensor.plug_energy" },
  },
  {
    type: "climate",
    path: climatePath,
    target: place,
    saved: savedClimate,
    oldLabel: "Humidity",
    oldId: "sensor.humidity",
    newLabel: "Temperature",
    newId: "sensor.temperature",
    assignment: { temperature: "sensor.temperature" },
  },
])("editing a $type sensor changes only the entities on its existing link", async (example) => {
  const { path, target, saved, oldLabel, oldId, newLabel, newId, assignment } = example;
  const api = setupApi();
  api.route(`GET ${path}`, { body: { bindings: [saved] } });
  const address = `${path}/${target.id}`;
  api.route(`PUT ${address}`, ({ query }) =>
    query === `?revision=${saved.revision}`
      ? { body: { ...saved, revision: "428d6ca7-2463-46fb-b774-6eea8f90a423", entities: assignment } }
      : { status: 409 },
  );
  const { user, opener, dialog } = await edit(`Edit ${saved.device_name} for ${target.name}`);
  const oldChoice = (await dialog.findByRole("combobox", { name: `${oldLabel} · optional` })) as HTMLSelectElement;
  expect(oldChoice.value).toBe(oldId);
  expect(dialog.getByText(saved.device_name)).toBeTruthy();
  expect(dialog.getByText(target.name)).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Change device" })).toBeNull();
  expect(dialog.queryByRole("combobox", { name: /Link to/ })).toBeNull();
  await user.selectOptions(dialog.getByRole("combobox", { name: `${newLabel} · optional` }), newId);
  await user.selectOptions(oldChoice, "");
  await user.click(dialog.getByRole("button", { name: "Save changes" }));

  await screen.findByText("Sensor updated.");
  expect(document.activeElement).toBe(opener);
  expect(screen.getByText(`${target.name} · ${newLabel}`)).toBeTruthy();
  expect(api.sent("DELETE", address)).toEqual([]);
  expect(nth(api.sent("PUT", address), 0).body).toEqual({
    device_id: saved.device_id,
    source,
    ...(example.type === "climate" ? { device_name: saved.device_name, source_id: sourceId } : {}),
    entities: assignment,
  });
});

test.each([
  { connectionFailed: false, role: "button", name: "Add sensor" },
  { connectionFailed: true, role: "heading", name: "Sensors" },
])("a stale edit returns focus to $name while the binding refreshes", async ({ connectionFailed, role, name }) => {
  const api = setupApi();
  api.route(`GET ${powerPath}`, { body: { bindings: [savedPower] } });
  const user = userEvent.setup();
  render(<Settings />);
  if (connectionFailed) {
    api.route(`POST ${testPath}`, () => {
      api.route(`GET ${connectionPath}`, {
        body: {
          url,
          token_saved: true,
          revision,
          status: { state: "not_connected", reason: "Home Assistant could not be reached." },
        },
      });
      return { status: 502 };
    });
    await user.click(await screen.findByRole("button", { name: "Test connection" }));
    await screen.findByText("Not connected");
    expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();
  }

  const editName = "Edit Smart plug for Prism printer";
  const opener = await screen.findByRole("button", { name: editName });
  await user.click(opener);
  const dialog = within(await screen.findByRole("dialog", { name: "Edit sensor" }));
  const energy = await dialog.findByRole("combobox", { name: /Cumulative energy/ });
  const current = {
    ...savedPower,
    revision: "428d6ca7-2463-46fb-b774-6eea8f90a423",
    entities: { energy: "sensor.plug_energy" },
  };
  let finishRefresh = () => {};
  const refresh = new Promise<{ body: { bindings: (typeof current)[] } }>((resolve) => {
    finishRefresh = () => resolve({ body: { bindings: [current] } });
  });
  api.route(`GET ${powerPath}`, () => refresh);
  api.route(`PUT ${powerPath}/${printer.id}`, {
    status: 409,
    body: { error: "This sensor binding changed. Open it again to review the current assignments." },
  });
  await user.selectOptions(energy, "sensor.plug_energy");
  await user.click(dialog.getByRole("button", { name: "Save changes" }));
  expect(await screen.findByText(/open it again to review/i)).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText("Sensor updated.")).toBeNull();
  expect(opener.isConnected).toBe(false);
  const sensors = within(screen.getByRole("region", { name: "Sensors" }));
  expect(document.activeElement).toBe(sensors.getByRole(role, { name }));

  finishRefresh();
  await user.click(await sensors.findByRole("button", { name: editName }));
  const reopened = within(await screen.findByRole("dialog"));
  const updated = (await reopened.findByRole("combobox", { name: /Cumulative energy/ })) as HTMLSelectElement;
  expect(updated.value).toBe("sensor.plug_energy");
});

test("editing explains when discovery no longer contains the saved device without removing it", async () => {
  const api = setupApi();
  api.route(`GET ${powerPath}`, { body: { bindings: [savedPower] } });
  api.route(`GET ${devicesPath}`, { body: { devices: [monitor], source, source_id: sourceId } });
  const { user, dialog } = await edit("Edit Smart plug for Prism printer");
  expect((await dialog.findByRole("alert")).textContent).toMatch(/saved device.*not available.*still linked/i);
  expect(dialog.queryByRole("button", { name: "Save changes" })).toBeNull();
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText("Prism printer · Live power")).toBeTruthy();
  expect(api.sent("DELETE", `${powerPath}/${printer.id}`)).toEqual([]);
});

test("an undiscoverable saved entity must be explicitly replaced or cleared", async () => {
  const api = setupApi();
  const saved = { ...savedClimate, entities: { ...savedClimate.entities, temperature: "sensor.former" } };
  api.route(`GET ${climatePath}`, { body: { bindings: [saved] } });
  const { user, dialog } = await edit("Edit Climate monitor for Cube shelf");
  const temperature = (await dialog.findByRole("combobox", { name: /Temperature/ })) as HTMLSelectElement;
  const save = dialog.getByRole("button", { name: "Save changes" }) as HTMLButtonElement;
  expect(temperature.value).toBe("sensor.former");
  expect(within(temperature).getByRole("option", { name: /unavailable.*sensor.former/i })).toBeTruthy();
  expect(save.disabled).toBe(true);
  await user.selectOptions(temperature, "");
  expect(save.disabled).toBe(false);
});

test("a saved climate source cannot be edited against a different source with the same device ID", async () => {
  const api = setupApi();
  api.route(`GET ${climatePath}`, { body: { bindings: [savedClimate] } });
  api.route(`GET ${devicesPath}`, {
    body: { devices: [monitor], source, source_id: "428d6ca7-2463-46fb-b774-6eea8f90a423" },
  });
  const { dialog } = await edit("Edit Climate monitor for Cube shelf");
  expect((await dialog.findByRole("alert")).textContent).toMatch(/different home assistant connection/i);
  expect(dialog.queryByRole("button", { name: "Save changes" })).toBeNull();
});

test("a save conflict keeps the entity choices and does not claim a sensor was added", async () => {
  const api = setupApi();
  api.route(`PUT ${powerPath}/${printer.id}`, () => {
    api.route(`GET ${powerPath}`, { body: { bindings: [{ ...savedPower, device_name: "Another sensor" }] } });
    return { status: 409, body: { error: "This printer already has a sensor." } };
  });
  const { user, dialog } = await begin("power");
  const role = dialog.getByRole("combobox", { name: /Live power/ }) as HTMLSelectElement;
  await user.selectOptions(role, "sensor.plug_power");
  await user.selectOptions(await dialog.findByRole("combobox", { name: "Link to printer" }), printer.id);
  await user.click(dialog.getByRole("button", { name: "Add sensor" }));
  expect((await dialog.findByRole("alert")).textContent).toBe("This printer already has a sensor.");
  expect(role.value).toBe("sensor.plug_power");
  expect(
    ((await dialog.findByRole("option", { name: "Prism printer (already linked)" })) as HTMLOptionElement).disabled,
  ).toBe(true);
});

test.each(["power", "climate"] as const)("a stale %s source sends the picker back to fresh discovery", async (type) => {
  const api = setupApi();
  const isPower = type === "power";
  const destination = isPower ? printer : place;
  const device = isPower ? plug : monitor;
  const target = `${isPower ? powerPath : climatePath}/${destination.id}`;
  const replacementSource = isPower ? "https://another-ha.example" : source;
  const replacementId = "9bb46683-fec3-4fd7-bb34-ae17c7440c89";
  const replacement = { ...device, id: "replacement", name: "Replacement sensor" };
  const error = `The Home Assistant ${isPower ? "address" : "connection"} changed. Choose a device again.`;
  api.route(`PUT ${target}`, () => {
    api.route(`GET ${devicesPath}`, {
      body: { devices: [replacement], source: replacementSource, source_id: replacementId },
    });
    api.route(`PUT ${target}`, {
      body: {
        ...(isPower ? savedPower : { ...savedClimate, source_id: replacementId }),
        device_id: replacement.id,
        device_name: replacement.name,
      },
    });
    return { status: 409, body: { error, code: "home_assistant_source_changed" } };
  });

  const { user, dialog } = await begin(type);
  async function save() {
    await user.selectOptions(
      dialog.getByRole("combobox", { name: isPower ? /Live power/ : /Humidity/ }),
      nth(device.entities, 0).id,
    );
    await user.selectOptions(
      await dialog.findByRole("combobox", { name: isPower ? "Link to printer" : "Link to place" }),
      destination.id,
    );
    await user.click(dialog.getByRole("button", { name: "Add sensor" }));
  }
  await save();

  expect((await dialog.findByRole("alert")).textContent).toBe(error);
  const next = await dialog.findByRole("button", { name: /Replacement sensor/ });
  expect(dialog.getByText(replacementSource)).toBeTruthy();
  await user.click(next);
  await save();
  expect(await screen.findByText("Replacement sensor")).toBeTruthy();
  expect(nth(api.sent("PUT", target), 1).body).toMatchObject({
    device_id: replacement.id,
    source: replacementSource,
    ...(isPower ? {} : { source_id: replacementId }),
  });
});

test("a failed climate list leaves power sensors available", async () => {
  const api = setupApi();
  api.route(`GET ${climatePath}`, { status: 502 });
  api.route(`GET ${powerPath}`, { body: { bindings: [savedPower] } });
  const user = userEvent.setup();
  render(<Settings />);
  expect((await screen.findByRole("alert")).textContent).toBe("Could not read saved climate sensors.");
  expect(await screen.findByText(/Prism printer · Live power/)).toBeTruthy();
  api.route(`GET ${climatePath}`, { body: { bindings: [savedClimate] } });
  await user.click(screen.getByRole("button", { name: "Retry climate sensors" }));
  expect(await screen.findByText(/Cube shelf · Humidity/)).toBeTruthy();
});

test("saved sensors are listed and removal is confirmed before deleting the place binding", async () => {
  const api = setupApi();
  api.route(`GET ${powerPath}`, { body: { bindings: [savedPower] } });
  api.route(`GET ${climatePath}`, { body: { bindings: [savedClimate] } });
  const removePath = `${climatePath}/${place.id}`;
  api.route(`DELETE ${removePath}`, ({ query }) =>
    query === "?revision=7646da72-d488-4d79-a834-42ffa511dc1a" ? { status: 204 } : { status: 400 },
  );
  const user = userEvent.setup();
  render(<Settings />);
  expect(await screen.findByText(/Prism printer · Live power/)).toBeTruthy();
  const remove = await screen.findByRole("button", { name: "Remove Climate monitor from Cube shelf" });
  await user.click(remove);
  const confirmation = within(await screen.findByRole("alertdialog"));
  await user.click(confirmation.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText(/Cube shelf · Humidity/)).toBeTruthy();
  expect(api.sent("DELETE", removePath)).toEqual([]);
  await user.click(remove);
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove sensor" }));
  await screen.findByText("Sensor removed.");
  expect(screen.queryByText("Climate monitor")).toBeNull();
  expect(screen.getByText("Smart plug")).toBeTruthy();
  expect(api.sent("DELETE", removePath)).toHaveLength(1);
});

test("a dormant climate sensor can be unlinked after removing the newer Home Assistant connection", async () => {
  const api = setupApi();
  const disconnected = {
    state: "disconnected",
    checked_at: "2026-12-19T15:00:00Z",
    disconnected_at: "2026-12-19T14:59:00Z",
    reason: "Home Assistant could not be reached.",
  };
  api.route(`GET ${connectionPath}`, { body: { url, token_saved: true, revision, status: disconnected } });
  api.route(`GET ${climatePath}`, { body: { bindings: [savedClimate] } });
  api.route(`DELETE ${connectionPath}`, () => {
    api.route(`GET ${connectionPath}`, { body: { url: null, token_saved: false } });
    return { status: 204 };
  });
  api.route(`DELETE ${climatePath}/${place.id}`, ({ query }) => {
    if (query !== `?revision=${savedClimate.revision}`) return { status: 400 };
    api.route(`GET ${climatePath}`, { body: { bindings: [] } });
    return { status: 204 };
  });

  const user = userEvent.setup();
  render(<Settings />);
  await screen.findByText("Disconnected");
  await user.click(screen.getByRole("button", { name: "Remove connection" }));
  const confirmation = within(await screen.findByRole("alertdialog", { name: "Remove connection?" }));
  await user.click(confirmation.getByRole("button", { name: "Remove connection" }));
  expect((await screen.findByLabelText<HTMLInputElement>("Home Assistant URL")).value).toBe("");
  const sensors = within(await screen.findByRole("region", { name: "Sensors" }));
  const remove = await sensors.findByRole("button", { name: "Remove Climate monitor from Cube shelf" });
  expect(sensors.queryByRole("button", { name: "Add sensor" })).toBeNull();
  expect(sensors.queryByRole("button", { name: /Edit/ })).toBeNull();

  await user.click(remove);
  const unlink = within(await screen.findByRole("alertdialog", { name: "Remove sensor?" }));
  await user.click(unlink.getByRole("button", { name: "Remove sensor" }));
  await screen.findByText("Sensor removed.");
  expect(screen.queryByRole("region", { name: "Sensors" })).toBeNull();
  expect(screen.getByRole("button", { name: "Test and save" })).toBeTruthy();
});

test("a stale removal confirmation leaves the replacement linked and requires a new confirmation", async () => {
  const api = setupApi();
  api.route(`GET ${powerPath}`, { body: { bindings: [savedPower] } });
  const removePath = `${powerPath}/${printer.id}`;
  const replacement = {
    ...savedPower,
    revision: "428d6ca7-2463-46fb-b774-6eea8f90a423",
    device_name: "Replacement plug",
  };
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Remove Smart plug from Prism printer" }));
  const dialog = within(await screen.findByRole("alertdialog"));
  api.route(`GET ${powerPath}`, { body: { bindings: [replacement] } });
  api.route(`DELETE ${removePath}`, ({ query }) => {
    if (query === "?revision=a66e5083-870b-46fe-8409-35c84bcb0610") {
      return { status: 409, body: { error: "This sensor binding changed. Review it before removing it." } };
    }
    if (query === "?revision=428d6ca7-2463-46fb-b774-6eea8f90a423") return { status: 204 };
    return { status: 400 };
  });
  await user.click(dialog.getByRole("button", { name: "Remove sensor" }));
  const remove = await screen.findByRole("button", { name: "Remove Replacement plug from Prism printer" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.getByRole("alert").textContent).toBe("This sensor binding changed. Review it before removing it.");
  expect(screen.queryByText("Sensor removed.")).toBeNull();

  await user.click(remove);
  const newDialog = within(await screen.findByRole("alertdialog"));
  expect(newDialog.getByText(/Unlink Replacement plug/)).toBeTruthy();
  await user.click(newDialog.getByRole("button", { name: "Remove sensor" }));
  await screen.findByText("Sensor removed.");
  expect(screen.queryByText("Replacement plug")).toBeNull();
});
