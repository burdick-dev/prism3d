import { type Session as AccessSession, runtimeFor } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fakeApi } from "../../__tests__/fixture";
import type { Dryer, Session } from "../../data/automatic-drying";
import type { DryingRun } from "../../data/drying";
import type { Chip, PlaceCard, Places } from "../../data/places";
import type { FilamentName, Shelf, Spool } from "../../data/spools";
import "../dryer-sessions";
import "../drying-history";
import "../manage-dryer";

export const DRYER = "DR5";
export const NAME = "Sunlu dryer";
export const AUTOMATIC = `/api/filament/automatic-drying/${DRYER}`;
export const ASSISTED = `/api/filament/assisted-drying/${DRYER}`;
export const PLACES = "/api/filament/places";
export const SHELF = "/api/filament/spools";
export const CODE = "K7Q2M";
export const SPOOL = `${SHELF}/${CODE}`;
export const DRYING = "/api/filament/drying";
export const start = "2026-01-02T14:02:15.123456+03:00";
export const end = "2026-01-02T14:02:17.123456+03:00";
export const config = { start_watts: 40, standby_watts: 5, start_seconds: 120, stop_seconds: 900 };
export const session: Session = {
  id: "short-session",
  revision: "old-revision",
  started_at: start,
  ended_at: end,
  detected_start: start,
  detected_end: end,
  last_reading: end,
  target_temperature_celsius: null,
  target_seconds: null,
  peak_temperature_celsius: null,
  power_interrupted: false,
  status: "recorded",
  reason: null,
  watts: null,
  peak_watts: 48,
  energy_kwh: 0.21,
  corrected: false,
  spools: [{ code: CODE, started_at: start, ended_at: end }],
};
export const interrupted: Session = {
  ...session,
  status: "review",
  reason: "interrupted",
  detected_end: null,
  ended_at: null,
  energy_kwh: null,
  spools: [{ code: CODE, started_at: start, ended_at: null }],
};
export const unassigned: Session = { ...session, status: "review", reason: "unassigned", spools: [] };
export const active: Session = { ...interrupted, status: "active", watts: 42, reason: null };
export const dryer: Dryer = { power_linked: true, meter_name: "Dryer plug", config: null, sessions: [] };
export const correctionPath = `${AUTOMATIC}/${session.id}`;
export const finishPath = `${ASSISTED}/${session.id}/finish`;
export const local = (text: string) => new Date(text).toISOString();

export const run = (id: string, changes: Partial<DryingRun> = {}): DryingRun => ({
  id,
  place: { code: DRYER, name: NAME },
  started_at: local("2026-01-02T14:00"),
  temperature_celsius: 55,
  hours: 6,
  notes: null,
  updated_at: end,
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
  spools: [{ code: CODE, color: "Aqua Blue" }],
  ...changes,
});

const pla: FilamentName = {
  id: "pla",
  brand: "Example",
  name: "PLA",
  material: "PLA",
  diameters: [1.75],
  drying: { temperature: 55, hours: 6 },
};

function chip(code: string, name: string, filament: FilamentName | null = pla): Chip {
  return {
    code,
    id: `id-${code}`,
    color: { id: code, name, hex: "336699", hexes: [], transmission_distance: null },
    filament,
    remaining_grams: 740,
    starting_grams: 1000,
    running_low: false,
    column: null,
    row: null,
    position: null,
    home: null,
    taken_out: null,
  };
}

const blue = chip(CODE, "Aqua Blue");
const orange = chip("M2FZC", "Orange", { ...pla, drying: { temperature: 65, hours: 4 } });
const black = chip("B3XR9", "Black");
const unknown = chip("ABCDE", "Unknown", null);
let epoch = 0;

const place: PlaceCard = {
  code: DRYER,
  name: NAME,
  kind: "dryer",
  columns: null,
  rows: null,
  dehumidifier: false,
  position: 0,
  printer: null,
  label: null,
  unit_model: null,
  positions: null,
  attached: false,
  last_dried: null,
  reported: [],
  notes: [],
  spools: [blue],
};
const places: Places = { places: [place], not_placed: [black, orange, unknown] };
const listed = (spool: Chip) => ({ ...spool, place: null, seller: null, order_number: null });
const shelf: Shelf = {
  attribution: null,
  counts: { spools: 3, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
  groups: [
    { filament: pla, spools: [listed(blue), listed(black)] },
    { filament: orange.filament, spools: [listed(orange)] },
  ],
};
export const spool: Spool = {
  ...listed(blue),
  place: { code: DRYER, name: NAME, kind: "dryer", path: NAME, column: null, row: null, position: null },
  custom: false,
  filament: { ...pla, density: null },
  datasheet: [],
  bought_as: null,
  holder: null,
  bought_on: null,
  price: null,
  currency: null,
  lot: null,
  notes: null,
  added_at: start,
  archived_at: null,
  archive_reason: null,
  removed_at: null,
  on_order: false,
  home: null,
  tags: [],
  drying: [],
  prints: [],
  history: [],
};

type Request = { path: string; method: string; body: unknown };
type Reply = { status: number; body?: unknown };
type Route = Reply | ((request: Request) => Reply | Promise<Reply>);

export const json = (body: unknown, status = 200): Reply => ({ body, status });
export const status = (code: number): Reply => ({ status: code });

function sessionFor(role: "member" | "guest" | "admin"): AccessSession {
  const next = ++epoch;
  const profile = { profile: "fixture", version: 1 };
  if (role === "member") return { epoch: next, access: { ...profile, role, printer_ids: null } };
  if (role === "admin") return { epoch: next, access: { ...profile, role } };
  return { epoch: next, access: { role } };
}

function browser(role: "member" | "guest" | "admin") {
  // Use a new session in the shared document runtime and substitute only HTTP/SSE.
  document.body.replaceChildren();
  const api = fakeApi({
    [`GET ${PLACES}`]: json(places),
    [`GET ${SHELF}`]: json(shelf),
    [`GET ${SPOOL}`]: json(spool),
    [`GET ${AUTOMATIC}`]: json(dryer),
  });
  const events = api.stream("/api/filament/events");
  const requests: Request[] = [];
  const routes = {
    set(key: string, reply: Route) {
      api.route(key, ({ method, path, query, body }) => {
        const request = { method, path: path + query, body: body ?? null };
        if (method !== "GET") requests.push(request);
        return typeof reply === "function" ? reply(request) : reply;
      });
    },
  };
  routes.set(`PUT ${SPOOL}/place`, status(404));
  routes.set(`PUT ${SHELF}/M2FZC/place`, status(404));
  routes.set(`POST ${ASSISTED}`, status(404));
  routes.set(`POST ${finishPath}`, status(404));
  routes.set(`POST ${DRYING}`, status(404));
  routes.set(`PATCH ${DRYING}/typed`, status(404));
  const runtime = runtimeFor(document);
  runtime.setSession(sessionFor(role));
  const root = document.createElement("div");
  document.body.append(root);
  return {
    root,
    screen: within(root),
    runtime,
    routes,
    requests,
    changed() {
      events.send("places", { ids: [DRYER] });
    },
  };
}

export function openDryer(data: Partial<Dryer> = {}, role: "member" | "guest" | "admin" = "member") {
  const fixture = browser(role);
  fixture.routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, ...data }));
  const shown = document.createElement("filament-dryer-sessions");
  shown.code = DRYER;
  shown.name = NAME;
  fixture.root.append(shown);
  return { ...fixture, shown };
}

export function openManage(data: Partial<Dryer> = {}) {
  const fixture = browser("admin");
  fixture.routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, ...data }));
  const shown = document.createElement("filament-manage-dryer");
  shown.code = DRYER;
  shown.name = NAME;
  fixture.root.append(shown);
  return { ...fixture, shown };
}

export function openHistory(data: Partial<Spool> = {}, options: { narrow?: boolean; role?: "member" | "guest" } = {}) {
  const fixture = browser(options.role ?? "member");
  fixture.routes.set(`GET ${SPOOL}`, json({ ...spool, ...data }));
  const shown = document.createElement("filament-drying-history");
  shown.code = CODE;
  shown.narrow = options.narrow ?? false;
  fixture.root.append(shown);
  return { ...fixture, shown };
}

type Queries = ReturnType<typeof within>;
export async function click(screen: Queries, name: string | RegExp) {
  const button = await waitFor(() => {
    const control = screen.getByRole("button", { name });
    if (control instanceof HTMLButtonElement && control.disabled) throw new Error(`${name} is disabled`);
    return control;
  });
  fireEvent.click(button);
}

export async function closed(screen: Queries, name?: string) {
  await waitFor(() => {
    if (screen.queryAllByRole("dialog", name === undefined ? {} : { name }).length) {
      throw new Error(name ? `${name} is still open` : "A drying dialog is still open");
    }
  });
}
export const dialog = async (screen: Queries, name: string) => within(await screen.findByRole("dialog", { name }));
export function field(screen: Queries, name: string) {
  const input = screen.getByLabelText(name);
  if (!(input instanceof HTMLInputElement)) throw new Error(`No input for ${name}`);
  return input;
}
export const enter = (screen: Queries, name: string, value: string) =>
  fireEvent.input(field(screen, name), { target: { value } });
export const choose = async (screen: Queries, name: string, value: string) =>
  fireEvent.change(await screen.findByRole("combobox", { name }), { target: { value } });
export function submit(screen: Queries, name: string) {
  const control = screen.getByRole("button", { name });
  const form = control instanceof HTMLButtonElement ? control.form : null;
  if (!form) throw new Error(`No form for ${name}`);
  fireEvent.submit(form);
}
