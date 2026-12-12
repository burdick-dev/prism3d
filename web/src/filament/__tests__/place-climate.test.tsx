import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { places, SHELF_A } from "./place-fixtures";
import { shelf } from "./spool-fixtures";

const source = "http://home-assistant.example";
const binding = {
  place_id: SHELF_A,
  device_id: "shelf-monitor",
  device_name: "Shelf monitor",
  source,
  entities: { humidity: "sensor.shelf_humidity", temperature: "sensor.shelf_temperature" },
};
const readings = {
  "sensor.shelf_humidity": { kind: "humidity", state: "41", unit: "%" },
};

function routes(readingSource = source) {
  return {
    "GET /api/filament/place-climate": { body: { bindings: [binding] } },
    "POST /api/home-assistant/climate/readings": { body: { source: readingSource, readings } },
  };
}

test("Places shows humidity once on its bound shelf without a dehumidifier", async () => {
  window.history.replaceState(null, "", "/filament/places");
  fakeApi({ "GET /api/filament/places": { body: places }, ...routes() });
  render(<FilamentApp />);
  const card = within(await screen.findByRole("region", { name: "Shelf A" }));
  expect(await card.findByText("41% RH")).toBeTruthy();
  expect(card.getAllByText("41% RH")).toHaveLength(1);
  expect(card.getByText("Unavailable")).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "Dry cabinet" })).queryByText("Humidity")).toBeNull();
});

test("One place does not show a value from a different Home Assistant address", async () => {
  window.history.replaceState(null, "", `/filament/places/${SHELF_A}`);
  fakeApi({
    [`GET /api/filament/places/${SHELF_A}`]: {
      body: { place: { ...places.places[0], path: "Shelf A" }, shelf },
    },
    ...routes("http://other-home-assistant.example"),
  });
  render(<FilamentApp />);
  const climate = within(await screen.findByRole("list", { name: "External climate" }));
  expect(climate.getAllByText("Unavailable")).toHaveLength(2);
  expect(climate.queryByText("41% RH")).toBeNull();
});
