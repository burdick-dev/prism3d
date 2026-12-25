import { expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/dom";
import { admin } from "../../__tests__/fixture";
import { AMS, DETACHED, DRYER, LEFT, place, places, rack, SHELF_A } from "./answers";
import { mountDetail, mountPlaces, path, region, streamPath, usePlaceFixture } from "./fixture";

usePlaceFixture();

const bindingsPath = "/api/filament/place-climate";
const readingsPath = "/api/home-assistant/climate/readings";
const bound = `GET ${bindingsPath}`;
const samples = `POST ${readingsPath}`;
const source = "http://ha.fixture.invalid";
const sourceId = "e5c948c1-a1c7-4c2c-8211-c045e61af28e";
const binding = {
  place: SHELF_A,
  device_name: "Shelf monitor",
  source,
  source_id: sourceId,
  entities: { humidity: "sensor.shelf_humidity", temperature: "sensor.shelf_temp" },
};
const readings = { "sensor.shelf_humidity": { kind: "humidity", state: "41", unit: "%" } };
const combined = {
  [bound]: { body: { bindings: [binding] } },
  [samples]: { body: { source, source_id: sourceId, readings } },
};

function climateValues(label: HTMLElement) {
  return within(label)
    .getAllByRole("listitem")
    .map((item) => item.getAttribute("data-reading"));
}

async function climate(name: string) {
  await screen.findByRole("region", { name });
  return await region(name).findByRole("list", { name: "External climate" });
}

test.each([false, true])(
  "a dryer combines sensors and distinguishes real zero from unavailable (standalone=%s)",
  async (standalone) => {
    const bindings = [
      { ...binding, place: DRYER, entities: { humidity: "sensor.shelf_humidity" } },
      {
        ...binding,
        place: DRYER,
        source_id: "retired",
        device_name: "Probe",
        entities: { temperature: "sensor.temp" },
      },
      { ...binding, place: DRYER, device_name: "Plug", entities: { power: "sensor.power", energy: "sensor.energy" } },
    ];
    const values = {
      ...readings,
      "sensor.temp": { kind: "temperature", state: "54", unit: "°C" },
      "sensor.power": { kind: "power", state: "0", unit: "W" },
      "sensor.energy": { kind: "energy", state: "2.317", unit: "kWh" },
    };
    const { api } = await mountPlaces(
      {
        [`GET ${path}`]: { body: places },
        [bound]: { body: { bindings } },
        [samples]: { body: { source, source_id: sourceId, readings: values } },
      },
      { access: admin, standalone },
    );
    const list = await climate("Sunlu dryer");
    expect(climateValues(list)).toEqual(["41% RH", "Unavailable", "0 W", "2.317 kWh"]);
    expect(within(list).queryByRole("button")).toBeNull();
    expect(api.sent("POST", readingsPath)[0]?.body).toEqual({
      entities: ["sensor.energy", "sensor.power", "sensor.shelf_humidity", "sensor.temp"],
    });
  },
);

test("readers see a reading once on its bound shelf without revealing sensor provenance", async () => {
  await mountPlaces({
    [`GET ${path}`]: { body: places },
    [bound]: { body: { bindings: [{ ...binding, source: "" }] } },
    [samples]: { body: { source: "", source_id: sourceId, readings } },
  });
  const list = await climate("Shelf A");
  expect(climateValues(list)).toEqual(["41% RH", "Unavailable"]);
  // This assertion protects the accidental disclosure of the configured device name.
  expect(within(list).queryByText("Shelf monitor")).toBeNull();
  expect(region("Dry cabinet").queryByRole("list", { name: "External climate" })).toBeNull();
});

test("independent readings stay visible beyond the 200-entity batch boundary", async () => {
  const shelves = Array.from({ length: 201 }, (_, index) => place(`shelf-${index}`, `Climate shelf ${index}`));
  const bindings = shelves.map(({ code }, index) => ({
    place: code,
    source,
    source_id: sourceId,
    entities: { humidity: `sensor.humidity_${String(index).padStart(3, "0")}` },
  }));
  await mountPlaces({
    [`GET ${path}`]: { body: { places: shelves, not_placed: [] } },
    [bound]: { body: { bindings } },
    [samples]: ({ body }) => {
      const entities = body && typeof body === "object" && "entities" in body ? body.entities : undefined;
      if (!Array.isArray(entities) || entities.length > 200) return { status: 422 };
      return {
        body: {
          source,
          source_id: sourceId,
          readings: Object.fromEntries(
            entities.map((id) => [
              id,
              { kind: "humidity", state: id === "sensor.humidity_200" ? "65" : "41", unit: "%" },
            ]),
          ),
        },
      };
    },
  });
  expect(climateValues(await climate("Climate shelf 0"))).toEqual(["41% RH"]);
  expect(climateValues(await climate("Climate shelf 200"))).toEqual(["65% RH"]);
});

test.each(["response", "network failure"])(
  "a failed bindings %s clears readings and a subsequent change recovers",
  async (failure) => {
    let stream: ReturnType<Awaited<ReturnType<typeof mountPlaces>>["api"]["stream"]> | undefined;
    const { api } = await mountPlaces(
      { [`GET ${path}`]: { body: places }, ...combined },
      {
        beforeMount: (api) => {
          stream = api.stream(streamPath);
        },
      },
    );
    const initial = await climate("Shelf A");
    expect(climateValues(initial)).toEqual(["41% RH", "Unavailable"]);
    api.route(bound, () => {
      if (failure === "network failure") throw new Error("Fixture offline");
      return { status: 500 };
    });
    stream?.send("places", {});
    await waitFor(() =>
      expect(region("Shelf A").queryByRole("list", { name: "External climate" }) === null).toBe(true),
    );
    api.route(bound, combined[bound]);
    stream?.send("places", {});
    expect(climateValues(await climate("Shelf A"))).toEqual(["41% RH", "Unavailable"]);
  },
);

test("new bindings appear while the Places element is open after a place notice", async () => {
  let stream: ReturnType<Awaited<ReturnType<typeof mountPlaces>>["api"]["stream"]> | undefined;
  const { api } = await mountPlaces(
    {
      [`GET ${path}`]: { body: places },
      ...combined,
      [bound]: { body: { bindings: [] } },
    },
    {
      beforeMount: (api) => {
        stream = api.stream(streamPath);
      },
    },
  );
  await screen.findByRole("region", { name: "Shelf A" });
  expect(region("Shelf A").queryByRole("list", { name: "External climate" })).toBeNull();
  api.route(bound, combined[bound]);
  stream?.send("places", {});
  expect(climateValues(await climate("Shelf A"))).toEqual(["41% RH", "Unavailable"]);
});

test.each([
  ["http://new.fixture.invalid", sourceId],
  [source, "new-generation"],
])("a detail never displays samples from a different source %s (%s)", async (readingSource, readingSourceId) => {
  await mountDetail(SHELF_A, "", {
    [`GET ${path}/${SHELF_A}`]: { body: { ...rack, place: { ...rack.place, code: SHELF_A } } },
    ...combined,
    [samples]: { body: { source: readingSource, source_id: readingSourceId, readings } },
  });
  expect(climateValues(await screen.findByRole("list", { name: "External climate" }))).toEqual([
    "Unavailable",
    "Unavailable",
  ]);
});

test("only bound readings are unavailable when the host's snapshots cannot be read", async () => {
  await mountDetail(SHELF_A, "", {
    [`GET ${path}/${SHELF_A}`]: { body: { ...rack, place: { ...rack.place, code: SHELF_A } } },
    ...combined,
    [samples]: () => {
      throw new Error("Fixture offline");
    },
  });
  expect(climateValues(await screen.findByRole("list", { name: "External climate" }))).toEqual([
    "Unavailable",
    "Unavailable",
  ]);
});

test("each printer location (attached AMS, holder and detached AMS) has its own climate", async () => {
  const bindings = [AMS, LEFT, DETACHED].map((code) => ({
    ...binding,
    place: code,
    entities: { humidity: `sensor.humidity_${code}` },
  }));
  await mountPlaces({
    [`GET ${path}`]: { body: places },
    [bound]: { body: { bindings } },
    [samples]: {
      body: {
        source,
        source_id: sourceId,
        readings: Object.fromEntries(
          [AMS, LEFT, DETACHED].map((code, index) => [
            `sensor.humidity_${code}`,
            { kind: "humidity", state: String(40 + index), unit: "%" },
          ]),
        ),
      },
    },
  });
  expect(climateValues(await climate("H2D Workshop A"))).toEqual(["40% RH"]);
  expect(climateValues(await climate("H2D Workshop External left"))).toEqual(["41% RH"]);
  expect(climateValues(await climate("H2D Workshop B"))).toEqual(["42% RH"]);
});

test("without the host, places do not request climate bindings or samples", async () => {
  const { api } = await mountPlaces({ [`GET ${path}`]: { body: places }, ...combined }, { host: false });
  await screen.findByRole("region", { name: "Shelf A" });
  expect(region("Shelf A").queryByRole("list", { name: "External climate" })).toBeNull();
  expect(api.sent("GET", bindingsPath)).toEqual([]);
  expect(api.sent("POST", readingsPath)).toEqual([]);
});
