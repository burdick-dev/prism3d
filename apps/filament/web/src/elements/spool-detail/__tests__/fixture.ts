import { fireEvent } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { mount, screen, within } from "../../../__tests__/fixture";
import type { PlaceCard } from "../../../data/places";
import type { Shelf, Spool, SpoolPlace } from "../../../data/spools";

export { screen, waitFor, within } from "../../../__tests__/fixture";
export const code = "K7Q2M";
export const replacement = "B3XR9";
export const at = "2026-01-02T14:02:15Z";
export const apiPath = "/api/filament/spools";
export const path = `${apiPath}/${code}`;
export const filament = {
  id: "example-pla",
  brand: "Example",
  name: "PLA",
  material: "PLA",
  diameters: [1.75],
  drying: { temperature: 55, hours: 6 },
  density: 1.32,
};
export const home = { code: "SHE", path: "Cube shelf, column 3, row 1", column: 3, row: 1 };
export const spool: Spool = {
  id: "stock-1",
  code,
  color: { id: "aqua", name: "Aqua Blue", hex: "5EBDDB", hexes: [], transmission_distance: 1.5 },
  place: {
    code: "AMS",
    name: "Workshop A",
    kind: "ams",
    path: "Workshop A, position 2",
    column: null,
    row: null,
    position: 2,
  },
  home,
  remaining_grams: 640,
  starting_grams: 1000,
  running_low: false,
  custom: false,
  filament,
  datasheet: [
    {
      property: "tensile_strength",
      direction: "XY",
      value: 55,
      plus_minus: null,
      low: null,
      high: null,
      approximate: false,
      made: null,
      unit: "MPa",
      standard: "ISO 527",
      source: "ofdb",
    },
  ],
  bought_as: "spool",
  holder: { kind: "own", empty_grams: 145 },
  bought_on: "2026-01-01",
  seller: "Example seller",
  order_number: "12345",
  price: "24.99",
  currency: "USD",
  lot: "Test lot",
  notes: null,
  added_at: at,
  archived_at: null,
  removed_at: null,
  on_order: false,
  archive_reason: null,
  tags: [],
  history: [],
  drying: [],
  prints: [],
};
export const archived: Spool = { ...spool, archived_at: at, remaining_grams: 0 };
export const shelf: Shelf = {
  attribution: null,
  counts: { spools: 2, in_printers: 1, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
  groups: [{ filament, spools: [spool, { ...spool, id: "stock-2", code: replacement, color: null }] }],
};

export function place(change: Pick<PlaceCard, "code" | "name" | "kind"> & Partial<PlaceCard>): PlaceCard {
  return {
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
    spools: [],
    ...change,
  };
}

export const storage: SpoolPlace = { ...home, name: "Cube shelf", kind: "shelf", position: null };
export const amsReview = "ec5cc76a-44ee-44d5-81b9-01453cf6c4de";
export const externalReview = "0f267657-0ee1-4dce-a3bc-4634a7946705";
export const places = {
  places: [
    place({ code: "SHE", name: "Cube shelf", kind: "shelf", columns: 3, rows: 2 }),
    place({ code: "CAB", name: "Cabinet", kind: "cabinet", columns: 1, rows: 2 }),
    place({ code: "DRY", name: "Dryer", kind: "dryer" }),
    place({
      code: "AMS",
      name: "Workshop A",
      kind: "ams",
      positions: 4,
      printer: { id: "printer-1", name: "Workshop", model: null, offline: false },
      attached: true,
      placement_reviews: [{ position: 3, token: amsReview }],
    }),
    place({
      code: "EXT",
      name: "External",
      kind: "external",
      label: "External",
      printer: { id: "printer-1", name: "Workshop", model: null, offline: false },
      attached: true,
      placement_reviews: [{ position: null, token: externalReview }],
    }),
    place({ code: "OLD", name: "Former holder", kind: "external", label: "External" }),
  ],
  not_placed: [],
};

type Routes = NonNullable<Parameters<typeof mount>[1]>;
type Options = NonNullable<Parameters<typeof mount>[2]>;

export function detail(record: Spool = spool, routes: Routes = {}, options: Options = {}) {
  return mount(
    "filament-spool-detail",
    {
      [`GET ${path}`]: { body: record },
      [`GET ${apiPath}`]: { body: shelf },
      [`GET ${apiPath}/used-up`]: { body: { spools: [] } },
      "GET /api/filament/places": { body: places },
      ...routes,
    },
    { narrow: false, ...options, attributes: { "record-id": code, ...options.attributes } },
  );
}

type Queries = ReturnType<typeof within>;

export async function click(name: string | RegExp, queries: Queries = screen) {
  await userEvent.click(await queries.findByRole("button", { name }));
}

export function enter(name: string, value: string, queries: Queries = screen) {
  fireEvent.input(queries.getByLabelText(name), { target: { value } });
}

export async function dialog(name: string | RegExp) {
  return within(await screen.findByRole("dialog", { name }));
}

export async function purchase() {
  await click(/More/);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Edit purchase" }));
  return dialog(/Edit purchase/);
}

export async function finishing() {
  const edited = await purchase();
  const summary = edited.getByText("Finished with it");
  fireEvent.click(summary);
  return edited;
}

export function submit(name: string, queries: Queries = screen) {
  const control = queries.getByRole("button", { name });
  const form = control instanceof HTMLButtonElement ? control.form : null;
  if (!form) throw new Error(`No form for ${name}`);
  fireEvent.submit(form);
}

export function remaining() {
  return screen.getByLabelText("Remaining weight").getAttribute("value");
}
