import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { AMS, DETACHED, LEFT, places } from "./place-fixtures";

test("attached and detached AMS units and external holders show their own climate readings", async () => {
  const source = "http://home-assistant.example";
  const source_id = "e5c948c1-a1c7-4c2c-8211-c045e61af28e";
  const targets = [
    { id: AMS, name: "H2D Workshop A", value: "21" },
    { id: DETACHED, name: "H2D Workshop B", value: "22" },
    { id: LEFT, name: "H2D Workshop External left", value: "23" },
  ];
  const sensor = (value: string) => `sensor.temperature_${value}`;
  window.history.replaceState(null, "", "/filament/places");
  fakeApi({
    "GET /api/filament/places": { body: places },
    "GET /api/filament/place-climate": {
      body: {
        bindings: targets.map(({ id, value }) => ({
          place_id: id,
          source,
          source_id,
          entities: { temperature: sensor(value) },
        })),
      },
    },
    "POST /api/home-assistant/climate/readings": {
      body: {
        source,
        source_id,
        readings: Object.fromEntries(
          targets.map(({ value }) => [sensor(value), { kind: "temperature", state: value, unit: "°C" }]),
        ),
      },
    },
  });
  render(<FilamentApp />);
  for (const { name, value } of targets) {
    const place = within(await screen.findByRole("region", { name }));
    const climate = within(await place.findByRole("list", { name: "External climate" }));
    expect(climate.getByText(`${value} °C`)).toBeTruthy();
  }
});
