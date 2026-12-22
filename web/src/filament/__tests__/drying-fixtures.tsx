// Drying runs and a spool page to record them on, for the drying tests.

import userEvent from "@testing-library/user-event";
import { render, screen } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { DryingRun } from "../data/drying";
import type { Spool } from "../data/spools";
import { DRYER, places } from "./place-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

export const SPOOL_PATH = "/api/filament/spools/K7Q2M";

/** Times in the test machine's own zone, as the screen shows them. */
export const local = (text: string) => new Date(text).toISOString();

export const run = (id: string, more: Partial<DryingRun> = {}): DryingRun => ({
  id,
  place: { code: DRYER, name: "Sunlu dryer" },
  started_at: local("2026-12-08T14:00"),
  temperature_celsius: 55,
  hours: 6,
  notes: null,
  updated_at: "2026-12-08T20:05:00.123456Z",
  from_ams: false,
  automatic_session_id: null,
  target_temperature_celsius: null,
  target_seconds: null,
  peak_temperature_celsius: null,
  detected_finish: false,
  corrected: false,
  session_peak_watts: null,
  session_energy_kwh: null,
  unit: null,
  spools: [
    { code: "K7Q2M", color: "Aqua Blue" },
    { code: "M2FZC", color: "Prusa Orange" },
  ],
  ...more,
});

export const inDryer: Spool = {
  ...spool12,
  place: {
    code: DRYER,
    name: "Sunlu dryer",
    kind: "dryer",
    path: "Sunlu dryer",
    column: null,
    row: null,
    position: null,
  },
};

/** Spool K7Q2M's page, with the dryers and spools Record drying offers. */
export async function openSpool(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  const api = fakeApi({
    [`GET ${SPOOL_PATH}`]: { body: spool },
    "GET /api/filament/places": { body: places },
    "GET /api/filament/spools": { body: shelf },
    ...routes,
  });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return { api, user: userEvent.setup() };
}

export const dryingCard = () => screen.getByRole("region", { name: "Drying" });
