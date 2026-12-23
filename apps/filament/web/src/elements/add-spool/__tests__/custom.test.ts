import { afterEach, expect, test } from "bun:test";
import { screen, waitFor, within } from "../../../__tests__/fixture";
import { labelPopup, restoreLabelPopup } from "../../../add-spool/__tests__/tab";
import { valuesOfFilament } from "../../../add-spool/custom-form";
import { today } from "../../../add-spool/form";
import { charcoalPage, polyterra } from "../../../catalog/__tests__/fixtures";
import type { SpoolValues } from "../../../data/spool-details";
import type { Shelf, Spool } from "../../../data/spools";
import { addPath, mountAdd } from "./fixture";

const aqua = { ...charcoalPage.color, name: "Aqua Blue" };
const filament = { ...polyterra.filament, brand: "Polymaker" };
const values = {
  ...valuesOfFilament(polyterra.filament),
  color: aqua,
  size: {
    weight: 1000,
    diameter: 1.75,
    refill: false,
    empty_spool_weight: 145,
  },
};
const linked: Spool = {
  id: "spool-12",
  code: "K7Q2M",
  color: aqua,
  place: null,
  remaining_grams: 825,
  starting_grams: 1000,
  running_low: false,
  seller: "Estore",
  order_number: "AB123",
  custom: false,
  filament,
  datasheet: [],
  bought_as: "spool",
  holder: null,
  bought_on: "2026-12-01",
  price: "25.50",
  currency: "USD",
  lot: "old-lot",
  notes: "old note",
  added_at: "2026-12-01T00:00:00Z",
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
const shelf: Shelf = {
  attribution: null,
  counts: { spools: 1, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
  groups: [{ filament, spools: [linked] }],
};
const details: SpoolValues = { custom: false, values, copy: values, yours: [] };
const links = {
  [`GET ${addPath}`]: { body: shelf },
  [`GET ${addPath}/K7Q2M`]: { body: linked },
  [`GET ${addPath}/K7Q2M/details`]: { body: details },
};

afterEach(restoreLabelPopup);

test("custom spool searches with the keyboard and starts with the chosen filament's values", async () => {
  const { api, user } = await mountAdd("?custom");
  const combo = await screen.findByRole("combobox", { name: "Catalog filament" });
  await user.type(combo, "polyterra");
  await screen.findByRole("listbox", { name: "Catalog filaments" });
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("listbox")).toBeNull();
  await user.type(combo, "polyterra");
  await screen.findByRole("option", { name: /PolyTerra PLA/, selected: true });
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("textbox", { name: "Brand" })).toHaveProperty("value", "Polymaker");
  expect(screen.getByRole("textbox", { name: "Product" })).toHaveProperty("value", "PolyTerra PLA");
  expect(screen.getByRole("textbox", { name: "Diameter" })).toHaveProperty("value", "1.75 mm");
  expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "Holding");
  expect(screen.getByRole("status", { name: "Catalog empty spool weight" }).tagName).toBe("P");
  await user.type(screen.getByRole("textbox", { name: "Color name" }), "Dark Gray");
  await user.type(screen.getByRole("textbox", { name: "Hex" }), "4a4a4a");
  await user.click(screen.getByRole("button", { name: /More details/ }));
  const bed = screen.getByRole("textbox", { name: "Bed" });
  await user.clear(bed);
  await user.type(bed, "50-60");
  const tensile = screen.getByRole("textbox", { name: "Tensile strength, X-Y" });
  expect(tensile).toHaveProperty("value", "52 MPa");
  expect(screen.getByRole("textbox", { name: "Tensile strength, Z" }).tagName).toBe("INPUT");
  expect(screen.queryByRole("textbox", { name: "Vicat softening" })).toBeNull();
  await user.click(screen.getByRole("button", { name: `Show all ${polyterra.filament.datasheet.length} ▸` }));
  expect(screen.getByRole("textbox", { name: "Vicat softening" })).toHaveProperty("value", "61 °C");
  await user.clear(tensile);
  await user.type(tensile, "48");
  expect(combo).toHaveProperty("value", "Polymaker PolyTerra PLA");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  expect(api.sent("POST", addPath)[0]?.body).toEqual({
    count: 1,
    starting_weight_grams: 1000,
    bought_as: "spool",
    empty_spool_weight_grams: 145,
    bought_on: today(),
    size: { weight: 1000, diameter: 1.75, refill: false },
    custom: {
      from: { filament: "polymaker-polyterra-pla" },
      values: {
        "color.name": "Dark Gray",
        "color.hex": "#4A4A4A",
        "filament.bed": { min: 50, max: 60 },
        "datasheet.tensile_strength.XY": {
          value: 48,
          low: null,
          high: null,
          approximate: false,
          unit: "MPa",
          plus_minus: null,
          standard: "ISO 527",
          made: null,
        },
      },
    },
  });
});

test("a failed catalog search offers a blank spool and previews only its edited values", async () => {
  const tabs = labelPopup();
  const { api, user } = await mountAdd("?custom", {
    "GET /api/filament/catalog/filaments": { status: 503 },
    [`POST ${addPath}`]: { status: 422, body: { error: "A spool needs a material." } },
  });
  await user.type(await screen.findByRole("combobox", { name: "Catalog filament" }), "zzz");
  await user.click(await screen.findByRole("button", { name: "Start blank" }));
  expect(screen.getByRole("radio", { name: /^Blank/ })).toHaveProperty("checked", true);
  await user.type(await screen.findByRole("textbox", { name: "Brand" }), "Acme");
  await user.type(screen.getByRole("textbox", { name: "Product" }), "Matte");
  await user.type(screen.getByRole("textbox", { name: "Color name" }), "Moss");
  await user.type(screen.getByRole("textbox", { name: "TD" }), "3.2");
  await user.type(screen.getByRole("textbox", { name: "Starting weight" }), "750");
  const preview = screen.getByRole("img", { name: "Label preview" }).getAttribute("src");
  const rendered = new URL(preview ?? "", window.location.origin);
  const edits = { brand: "Acme", "filament.name": "Matte", "color.name": "Moss", "color.transmission_distance": 3.2 };
  expect(JSON.parse(rendered.searchParams.get("custom") ?? "null")).toEqual({ from: null, values: edits });
  await user.click(screen.getByRole("button", { name: "Save and print label" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("add-refused");
  expect(tabs[0]?.closed).toBe(true);
  expect(api.sent("POST", addPath)[0]?.body).toEqual({
    count: 1,
    starting_weight_grams: 750,
    bought_as: "spool",
    bought_on: today(),
    size: { weight: 750, diameter: 1.75, refill: false },
    custom: { from: null, values: edits },
  });
});

test("one of your spools supplies an editable copy and keeps size and purchase type", async () => {
  const { api, user } = await mountAdd("?custom", links);
  await user.click(await screen.findByRole("radio", { name: /^One of your spools/ }));
  const choice = screen.getByRole("combobox", { name: "Your spool" });
  const option = await within(choice).findByRole("option", { name: /Aqua Blue · K7Q2M/ });
  await user.selectOptions(choice, option);
  const name = await screen.findByRole("textbox", { name: "Color name" });
  expect(name).toHaveProperty("value", "Aqua Blue");
  await user.clear(name);
  await user.type(name, "Aqua Mist");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  expect(api.sent("POST", addPath)[0]?.body).toMatchObject({
    starting_weight_grams: 1000,
    bought_as: "spool",
    size: { weight: 1000, diameter: 1.75, refill: false },
    custom: { from: { spool: "K7Q2M" }, values: { "color.name": "Aqua Mist" } },
  });
});

test("Add another like this preserves purchase details of a custom spool, not its lot", async () => {
  const custom = { ...linked, custom: true };
  const { api, user } = await mountAdd("?like=k7q2m", {
    ...links,
    [`GET ${addPath}/K7Q2M`]: { body: custom },
  });
  await screen.findByRole("heading", { name: "Add a custom spool" });
  expect(await screen.findByRole("textbox", { name: "Purchased from" })).toHaveProperty("value", "Estore");
  expect(screen.getByRole("textbox", { name: "Price" })).toHaveProperty("value", "25.50");
  expect(screen.getByRole("textbox", { name: "Lot" })).toHaveProperty("value", "");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  expect(api.sent("POST", addPath)[0]?.body).toMatchObject({
    seller: "Estore",
    order_number: "AB123",
    price: 25.5,
    custom: { from: { spool: "K7Q2M" }, values: {} },
  });
});

test("Add another like a linked spool uses its catalog color and copy ID", async () => {
  const { api, user } = await mountAdd("?like=K7Q2M", links);
  await screen.findByRole("heading", { name: "Add a spool" });
  expect(screen.getByRole("textbox", { name: "Purchase order number" })).toHaveProperty("value", "AB123");
  expect(screen.getByRole("link", { name: "← Spool K7Q2M" }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  expect(api.sent("POST", addPath)[0]?.body).toMatchObject({
    color_id: aqua.id,
    like: "K7Q2M",
    seller: "Estore",
    order_number: "AB123",
    price: 25.5,
  });
});

test("a spool no longer there cannot be copied", async () => {
  await mountAdd("?like=Z9PVB");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("copy-missing");
  expect(screen.getByRole("link", { name: "← Spool Z9PVB" }).getAttribute("href")).toBe("/filament/spools/Z9PVB");
});
