import { afterEach, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { FilamentHost, homeAssistantApp, selfHosted } from "../../filament/host";
import { Settings } from "../settings";
import {
  climatePath,
  connectionPath,
  devicesPath,
  powerPath,
  revision,
  sourceId,
  url,
} from "./home-assistant-fixtures";

const meter = {
  id: "meter",
  name: "Outlet",
  entities: [
    { kind: "plug_state", id: "switch.outlet", name: "Switch", state: "on" },
    { kind: "power", id: "sensor.load", name: "Load", state: "0", unit: "W" },
    { kind: "energy", id: "sensor.meter", name: "Total", state: "2", unit: "kWh" },
  ],
};
const probe = {
  id: "probe",
  name: "Probe",
  entities: [
    { kind: "temperature", id: "sensor.temp", name: "Temp", state: "22", unit: "°C" },
    { kind: "humidity", id: "sensor.rh", name: "RH", state: "50", unit: "%" },
    { kind: "power", id: "sensor.watts", name: "Watts", state: "2", unit: "W" },
  ],
};
const places = [
  { code: "SH2", name: "Storage", kind: "shelf" },
  { code: "DR2", name: "Bench dryer", kind: "dryer" },
  { code: "AM2", name: "Printer AMS", kind: "ams" },
  { code: "EX2", name: "Printer external", kind: "external" },
];
const prefix = "/api/hassio_ingress/opaque";

afterEach(() => {
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
});

function open(app: boolean, placesStatus = 200) {
  const mount = app ? prefix : "";
  if (app) {
    document.documentElement.dataset["filamentHost"] = "home-assistant";
    document.documentElement.dataset["ingressPath"] = prefix;
  }
  window.history.replaceState(null, "", `${mount}/settings`);
  const source = { source: app ? "supervisor" : url, source_id: sourceId };
  const existing = {
    ...source,
    device_name: "Probe",
    device_id: "probe",
    revision: "probe-revision",
    place: "DR2",
    entities: { temperature: "sensor.temp" },
  };
  const api = fakeApi({
    [`GET ${mount}${connectionPath}/status`]: { body: { state: "connected" } },
    [`GET ${mount}${connectionPath}`]: { body: { url, token_saved: true, revision } },
    [`GET ${mount}${devicesPath}`]: { body: { ...source, devices: [probe, meter] } },
    [`GET ${mount}${climatePath}`]: { body: { bindings: [existing] } },
    [`GET ${mount}/api/filament/places`]: { status: placesStatus, body: { places } },
  });
  render(
    <FilamentHost value={app ? homeAssistantApp : selfHosted}>
      <Settings />
    </FilamentHost>,
  );
  return { api, mount, source, user: userEvent.setup() };
}

test.each([true, false])(
  "standalone place links preserve siblings across add, edit and removal (App: %s)",
  async (app) => {
    const { api, mount, source, user } = open(app);
    const address = `${mount}${climatePath}/DR2`;
    const assignment = { ...source, device_id: meter.id, device_name: meter.name, entities: { power: "sensor.load" } };
    api.route(`PUT ${address}`, { body: { ...assignment, place: "DR2", revision: "first" } });
    const opener = await screen.findByRole("button", { name: "Add sensor" });
    opener.focus();
    await user.keyboard("{Enter}");
    const dialog = within(await screen.findByRole("dialog"));
    expect(await dialog.findByRole("searchbox", { name: "Search devices" })).toBeTruthy();
    expect(dialog.queryByText(/supervisor|printer|smart plug/i)).toBeNull();
    await user.click(dialog.getByRole("button", { name: /Outlet/ }));
    const target = dialog.getByRole("combobox", { name: "Link to place" });
    expect(
      within(target)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["Choose a place", "Bench dryer"]);
    await user.selectOptions(target, "DR2");
    expect(dialog.queryByText(/supervisor|printer|plug state/i)).toBeNull();
    await user.selectOptions(dialog.getByRole("combobox", { name: /Live power/ }), "sensor.load");
    await user.click(dialog.getByRole("button", { name: "Add sensor" }));
    expect(await screen.findByText("Bench dryer · Live power")).toBeTruthy();
    expect(document.activeElement).toBe(opener);
    expect(nth(api.sent("PUT", address), 0).body).toEqual(assignment);
    expect(api.sent("GET", mount + powerPath)).toEqual([]);
    expect(api.sent("GET", `${mount}/api/printers`)).toEqual([]);
    if (app) expect(api.sent("GET", mount + connectionPath)).toEqual([]);

    await user.click(screen.getByRole("button", { name: "Edit Probe for Bench dryer" }));
    const probeDialog = within(await screen.findByRole("dialog"));
    await probeDialog.findByRole("combobox", { name: /Temperature/ });
    expect(probeDialog.queryByRole("combobox", { name: /Live power/ })).toBeNull();
    await user.click(probeDialog.getByRole("button", { name: "Cancel" }));
    await user.click(screen.getByRole("button", { name: "Edit Outlet for Bench dryer" }));
    const edit = within(await screen.findByRole("dialog"));
    const updated = { ...assignment, entities: { energy: "sensor.meter" } };
    api.route(`PUT ${address}`, ({ query }) =>
      query === "?revision=first" ? { body: { ...updated, place: "DR2", revision: "second" } } : { status: 409 },
    );
    await user.selectOptions(await edit.findByRole("combobox", { name: /Live power/ }), "");
    await user.selectOptions(edit.getByRole("combobox", { name: /Cumulative energy/ }), "sensor.meter");
    await user.click(edit.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByText("Bench dryer · Cumulative energy")).toBeTruthy();
    expect(nth(api.sent("PUT", address), 1).body).toEqual(updated);
    api.route(`DELETE ${address}`, ({ query }) => ({ status: query === "?revision=second" ? 204 : 409 }));
    await user.click(screen.getByRole("button", { name: "Remove Outlet from Bench dryer" }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove sensor" }));
    expect(await screen.findByText("Sensor removed.")).toBeTruthy();
    expect(screen.queryByText("Outlet")).toBeNull();
    expect(screen.getByText("Bench dryer · Temperature")).toBeTruthy();
  },
);

test("an existing device cannot be added again and a shelf never accepts a meter", async () => {
  const { user, api, source } = open(false);
  await user.click(await screen.findByRole("button", { name: "Add sensor" }));
  const dialog = within(await screen.findByRole("dialog"));
  await user.click(await dialog.findByRole("button", { name: /Probe/ }));
  const target = dialog.getByRole("combobox", { name: "Link to place" });
  expect(within(target).getByRole<HTMLOptionElement>("option", { name: /Bench dryer/ }).disabled).toBe(true);
  expect(within(target).queryByRole("option", { name: /Printer/ })).toBeNull();
  await user.selectOptions(dialog.getByRole("combobox", { name: /Live power/ }), "sensor.watts");
  await user.selectOptions(target, "SH2");
  expect(dialog.queryByRole("combobox", { name: /Live power/ })).toBeNull();
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Add sensor" }).disabled).toBe(true);
  await user.selectOptions(dialog.getByRole("combobox", { name: /Humidity/ }), "sensor.rh");
  const assignment = { ...source, device_id: probe.id, device_name: probe.name, entities: { humidity: "sensor.rh" } };
  api.route(`PUT ${climatePath}/SH2`, { body: { ...assignment, place: "SH2", revision: "shelf" } });
  await user.click(dialog.getByRole("button", { name: "Add sensor" }));
  expect(await screen.findByText("Storage · Humidity")).toBeTruthy();
  expect(nth(api.sent("PUT", `${climatePath}/SH2`), 0).body).toEqual(assignment);
});

test("an edit waits for place eligibility and can retry the place lookup", async () => {
  const { api, user } = open(false, 503);
  await user.click(await screen.findByRole("button", { name: "Edit Probe for Place DR2" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByText("Could not read filament places.")).toBeTruthy();
  expect(dialog.queryByRole("combobox", { name: /Live power/ })).toBeNull();
  api.route("GET /api/filament/places", { body: { places } });
  await user.click(dialog.getByRole("button", { name: "Retry" }));
  expect(await dialog.findByText("Bench dryer")).toBeTruthy();
  expect(dialog.getByRole("combobox", { name: /Live power/ })).toBeTruthy();
});

test("another device can add a free role but not displace an existing link after a conflict", async () => {
  const { api, user, source } = open(true);
  await user.click(await screen.findByRole("button", { name: "Add sensor" }));
  const dialog = within(await screen.findByRole("dialog"));
  await user.click(await dialog.findByRole("button", { name: /Outlet/ }));
  await user.selectOptions(dialog.getByRole("combobox", { name: "Link to place" }), "DR2");
  await user.selectOptions(dialog.getByRole("combobox", { name: /Live power/ }), "sensor.load");
  const path = `${prefix}${climatePath}`;
  const other = {
    ...source,
    place: "DR2",
    device_id: "other",
    device_name: "Second meter",
    entities: { power: "sensor.other" },
    revision: "other",
  };
  api.route(`GET ${path}`, { body: { bindings: [other] } });
  api.route(`PUT ${path}/DR2`, { status: 409, body: { error: "This reading is linked." } });
  const save = dialog.getByRole<HTMLButtonElement>("button", { name: "Add sensor" });
  await user.click(save);
  expect(await dialog.findByText("This reading is linked.")).toBeTruthy();
  await waitFor(() => expect(dialog.queryByRole("combobox", { name: /Live power/ })).toBeNull());
  expect(save.disabled).toBe(true);
  await user.selectOptions(dialog.getByRole("combobox", { name: /Cumulative energy/ }), "sensor.meter");
  expect(save.disabled).toBe(false);
});
