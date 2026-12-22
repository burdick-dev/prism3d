import { expect, jest, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import { render as renderAdmin } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { FilamentApp } from "../app";
import { FilamentHost, selfHosted, workshop } from "../host";
import { DRYER, place, places, SHELF_A } from "./place-fixtures";
import { shelf } from "./spool-fixtures";

const bindingsPath = "/api/filament/place-climate";
const readingsPath = "/api/home-assistant/climate/readings";
const bindingsRoute = `GET ${bindingsPath}`;
const source = "http://home-assistant.example";
const sourceId = "e5c948c1-a1c7-4c2c-8211-c045e61af28e";
const binding = {
  place: SHELF_A,
  device_id: "shelf-monitor",
  device_name: "Shelf monitor",
  source,
  source_id: sourceId,
  entities: { humidity: "sensor.shelf_humidity", temperature: "sensor.shelf_temperature" },
};
const readings = {
  "sensor.shelf_humidity": { kind: "humidity", state: "41", unit: "%" },
};

function routes(readingSource = source, readingSourceId = sourceId) {
  return {
    [bindingsRoute]: { body: { bindings: [binding] } },
    [`POST ${readingsPath}`]: { body: { source: readingSource, source_id: readingSourceId, readings } },
  };
}

for (const host of [workshop, selfHosted]) {
  test(`${host.product} combines independent dryer readings without filling in missing or stale values`, async () => {
    window.history.replaceState(null, "", "/filament/places");
    const dryer = { ...binding, place: DRYER };
    const bindings = [
      { ...dryer, entities: { humidity: "sensor.shelf_humidity" } },
      {
        ...dryer,
        device_id: "probe",
        device_name: "Probe",
        source_id: "previous",
        entities: { temperature: "sensor.temp" },
      },
      {
        ...dryer,
        device_id: "meter",
        device_name: "Dryer plug",
        entities: { power: "sensor.power", energy: "sensor.energy" },
      },
    ];
    const values = {
      ...readings,
      "sensor.temp": { kind: "temperature", state: "54", unit: "°C" },
      "sensor.power": { kind: "power", state: "0", unit: "W" },
      "sensor.energy": { kind: "energy", state: "2.317", unit: "kWh" },
    };
    const api = fakeApi({
      "GET /api/filament/places": { body: places },
      [bindingsRoute]: { body: { bindings } },
      [`POST ${readingsPath}`]: { body: { source, source_id: sourceId, readings: values } },
    });
    renderAdmin(
      <FilamentHost value={host}>
        <FilamentApp />
      </FilamentHost>,
    );
    const card = within(await screen.findByRole("region", { name: "Sunlu dryer" }));
    const list = within(await card.findByRole("list", { name: "External climate" }));
    expect(list.getByText("41% RH")).toBeTruthy();
    expect(list.getByText("Unavailable")).toBeTruthy();
    expect(list.getByText("0 W")).toBeTruthy();
    expect(list.getByText("2.317 kWh")).toBeTruthy();
    expect(list.getByText("Dryer plug")).toBeTruthy();
    expect(list.getByText("Shelf monitor")).toBeTruthy();
    expect(list.queryByText("54 °C")).toBeNull();
    expect(list.queryByRole("button")).toBeNull();
    expect(nth(api.sent("POST", readingsPath), 0).body).toEqual({ entities: Object.keys(values) });
  });
}

test("Places shows humidity once on its bound shelf without a dehumidifier", async () => {
  window.history.replaceState(null, "", "/filament/places");
  fakeApi({ "GET /api/filament/places": { body: places }, ...routes() });
  render(<FilamentApp />);
  const card = within(await screen.findByRole("region", { name: "Shelf A" }));
  expect(await card.findByText("41% RH")).toBeTruthy();
  expect(card.getAllByText("41% RH")).toHaveLength(1);
  expect(card.getByText("Unavailable")).toBeTruthy();
  expect(card.queryByText("Shelf monitor")).toBeNull();
  expect(within(screen.getByRole("region", { name: "Dry cabinet" })).queryByText("Humidity")).toBeNull();
});

test("Places renders readings on both sides of the 200-entity snapshot limit", async () => {
  const shelves = Array.from({ length: 201 }, (_, index) => place(`shelf-${index}`, `Climate shelf ${index}`));
  const bindings = shelves.map(({ code }, index) => ({
    place: code,
    source,
    source_id: sourceId,
    entities: { humidity: `sensor.humidity_${index}` },
  }));
  window.history.replaceState(null, "", "/filament/places");
  fakeApi({
    "GET /api/filament/places": { body: { places: shelves, not_placed: [] } },
    [bindingsRoute]: { body: { bindings } },
    [`POST ${readingsPath}`]: ({ body }) => {
      const { entities } = body as { entities: string[] };
      if (entities.length > 200) return { status: 422 };
      return {
        body: {
          source,
          source_id: sourceId,
          readings: Object.fromEntries(
            entities.map((id) => [
              id,
              { kind: "humidity", unit: "%", state: id === "sensor.humidity_200" ? "65" : "41" },
            ]),
          ),
        },
      };
    },
  });
  render(<FilamentApp />);
  const first = within(await screen.findByRole("region", { name: "Climate shelf 0" }));
  const last = within(await screen.findByRole("region", { name: "Climate shelf 200" }));
  expect(await first.findByText("41% RH")).toBeTruthy();
  expect(await last.findByText("65% RH")).toBeTruthy();
});

test.each([
  ["a 500 response", () => ({ status: 500 })],
  [
    "a rejected request",
    () => {
      throw new TypeError("Network error");
    },
  ],
] as const)("Places clears stale climate and recovers after %s from bindings", async (_failure, fail) => {
  jest.useFakeTimers();
  try {
    window.history.replaceState(null, "", "/filament/places");
    const api = fakeApi({ "GET /api/filament/places": { body: places }, ...routes() });
    render(<FilamentApp />);
    await act(async () => {});
    const card = within(screen.getByRole("region", { name: "Shelf A" }));
    expect(card.getByText("41% RH")).toBeTruthy();
    const reads = api.sent("POST", readingsPath).length;

    api.route(bindingsRoute, fail);
    await act(async () => jest.advanceTimersByTime(30_000));
    expect(card.queryByText("41% RH")).toBeNull();
    expect(api.sent("POST", readingsPath)).toHaveLength(reads);

    api.route(bindingsRoute, { body: { bindings: [binding] } });
    await act(async () => jest.advanceTimersByTime(30_000));
    expect(card.getByText("41% RH")).toBeTruthy();
  } finally {
    jest.useRealTimers();
  }
});

test("an open Places page discovers bindings after an empty response", async () => {
  jest.useFakeTimers();
  try {
    window.history.replaceState(null, "", "/filament/places");
    const api = fakeApi({
      "GET /api/filament/places": { body: places },
      ...routes(),
      [bindingsRoute]: { body: { bindings: [] } },
    });
    const { unmount } = render(<FilamentApp />);
    await act(async () => {});
    const card = within(screen.getByRole("region", { name: "Shelf A" }));
    expect(card.queryByText("41% RH")).toBeNull();
    expect(api.sent("POST", readingsPath)).toHaveLength(0);

    api.route(bindingsRoute, { body: { bindings: [binding] } });
    await act(async () => jest.advanceTimersByTime(30_000));
    expect(card.getByText("41% RH")).toBeTruthy();

    unmount();
    const polls = api.sent("GET", bindingsPath).length;
    await act(async () => jest.advanceTimersByTime(30_000));
    expect(api.sent("GET", bindingsPath)).toHaveLength(polls);
  } finally {
    jest.useRealTimers();
  }
});

test.each([
  ["a different Home Assistant address", "http://other-home-assistant.example", sourceId],
  ["a new source at the original address", source, "9bb46683-fec3-4fd7-bb34-ae17c7440c89"],
])("One place does not show a value from %s", async (_scenario, readingSource, readingSourceId) => {
  window.history.replaceState(null, "", `/filament/places/${SHELF_A}`);
  fakeApi({
    [`GET /api/filament/places/${SHELF_A}`]: {
      body: { place: { ...places.places[0], path: "Shelf A" }, shelf },
    },
    ...routes(readingSource, readingSourceId),
  });
  render(<FilamentApp />);
  const climate = within(await screen.findByRole("list", { name: "External climate" }));
  expect(climate.getAllByText("Unavailable")).toHaveLength(2);
  expect(climate.queryByText("41% RH")).toBeNull();
});

test("One place shows its climate as unavailable when the readings cannot be reached", async () => {
  window.history.replaceState(null, "", `/filament/places/${SHELF_A}`);
  const api = fakeApi({
    [`GET /api/filament/places/${SHELF_A}`]: {
      body: { place: { ...places.places[0], path: "Shelf A" }, shelf },
    },
    ...routes(),
    [`POST ${readingsPath}`]: () => {
      throw new TypeError("offline");
    },
  });
  render(<FilamentApp />);
  const climate = within(await screen.findByRole("list", { name: "External climate" }));
  expect(climate.getAllByText("Unavailable")).toHaveLength(2);
  expect(api.sent("POST", readingsPath).length).toBeGreaterThan(0);
});
