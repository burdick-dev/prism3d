import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { AccessContext } from "../../access";
import { FilamentApp } from "../app";
import type { Dryer, Session } from "../data/automatic-drying";
import { STREAM } from "../data/changes";
import { FilamentHost, selfHosted, workshop } from "../host";
import { DRYER, places } from "./place-fixtures";
import { shelf } from "./spool-fixtures";

export const base = `/api/filament/automatic-drying/${DRYER}`;
export const config = { start_watts: 40, standby_watts: 5, start_seconds: 120, stop_seconds: 900 };
export const start = "2026-01-02T14:02:15.123456+03:00";
export const end = "2026-01-02T14:02:17.123456+03:00";
export const session: Session = {
  id: "46ae34fc-20dd-4cb1-9521-78cdff0f38a9",
  revision: "f47a8584-2820-4307-8339-abe40b2811ca",
  started_at: start,
  ended_at: end,
  detected_start: start,
  detected_end: end,
  target_temperature_celsius: null,
  target_seconds: null,
  peak_temperature_celsius: null,
  power_interrupted: false,
  last_reading: end,
  status: "recorded",
  reason: null,
  watts: null,
  peak_watts: 48,
  energy_kwh: 0.21,
  corrected: false,
  spools: [{ code: "K7Q2M", started_at: start, ended_at: end }],
};
export const interrupted: Session = {
  ...session,
  status: "review",
  reason: "interrupted",
  detected_end: null,
  ended_at: null,
  energy_kwh: null,
  spools: [{ code: "K7Q2M", started_at: start, ended_at: null }],
};
export const active: Session = { ...interrupted, status: "active", watts: 42, reason: null };
export const unassigned: Session = { ...session, status: "review", reason: "unassigned", spools: [] };
export const dryer: Dryer = { power_linked: true, meter_name: "Dryer plug", config: null, sessions: [] };
export const path = `${base}/${session.id}`;
export const button = (name: string | RegExp) => screen.getByRole("button", { name });
export const findButton = (name: string | RegExp) => screen.findByRole("button", { name });
export const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);

export function openDryer(data: Partial<Dryer> = {}, role: "member" | "admin" | "guest" = "member", host = workshop) {
  window.history.replaceState(null, "", `/filament/places/${DRYER}`);
  const place = { ...places.places.find(({ code }) => code === DRYER), path: "Sunlu dryer" };
  const api = fakeApi({
    [`GET /api/filament/places/${DRYER}`]: { body: { place, shelf } },
    "GET /api/filament/places": { body: places },
    "GET /api/filament/spools": { body: shelf },
    "GET /api/filament/spools/used-up": { body: { spools: [] } },
    [`GET ${base}`]: { body: { ...dryer, ...data } },
  });
  const stream = api.stream(STREAM);
  const access = { role, profile: "grace", version: 0, printer_ids: null };
  render(
    <AccessContext value={access}>
      <FilamentHost value={host}>
        <FilamentApp />
      </FilamentHost>
    </AccessContext>,
  );
  const changed = () => act(async () => stream.send("places", { ids: [DRYER] }));
  return { api, user: userEvent.setup(), changed };
}

export { selfHosted };
