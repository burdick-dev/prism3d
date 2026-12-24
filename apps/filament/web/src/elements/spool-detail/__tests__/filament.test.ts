import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import { card, cotton, page, polyterra } from "../../../catalog/__tests__/fixtures";
import type { InvoiceColor } from "../../../data/invoice";
import type { Suggestion } from "../../../data/linking";
import type { SpoolValues, Values } from "../../../data/spool-details";
import { click, code, detail, dialog, enter, filament, path, screen, spool, submit, waitFor, within } from "./fixture";

afterEach(() => {
  document.body.replaceChildren();
});

const detailsPath = `${path}/details`;
const catalog = "/api/filament/catalog/filaments";
const filamentPath = `${catalog}/${filament.id}`;
const catalogReply = {
  ...polyterra,
  filament: { ...polyterra.filament, colors: [cotton, { ...cotton, id: "other", name: "Other color" }] },
};
const size = { weight: 1000, diameter: 1.75, refill: false, empty_spool_weight: 145 };
const values: Values = {
  brand: "Example",
  filament: {
    ...filament,
    nozzle: { min: 190, max: 220 },
    bed: { min: 24, max: 40 },
    chamber: null,
    datasheet: spool.datasheet,
  },
  color: { name: "Aqua Blue", hex: "#5EBDDB", hexes: [], transmission_distance: 1.5 },
  sizes: [size],
  size,
};
const details: SpoolValues = {
  custom: false,
  values,
  copy: { ...values, filament: { ...values.filament, bed: { min: 25, max: 60 } } },
  yours: ["filament.bed"],
};

const custom = { ...spool, custom: true };
const unchosen = { ...spool, custom: false, color: null, filament: null, to_choose: "Invoice Blue" };
const color = { id: cotton.id, hex: cotton.hex, name: cotton.name, transmission_distance: null, hexes: [] };
const matched = { ...spool, to_choose: null, color };
const linkRoute = "POST /api/filament/spools/link";
const choicesRoute = `GET ${path}/choices`;
const suggestionRoute = `GET ${path}/link`;
const suggestion: Suggestion = {
  color,
  filament,
  spools: [code],
  rows: [{ key: "filament.bed", spool: { min: 24, max: 40 }, catalog: { min: 25, max: 60 }, spools: [code] }],
};
const candidate: InvoiceColor = {
  id: color.id,
  brand: filament.brand,
  filament: filament.name,
  filament_id: filament.id,
  material: filament.material,
  color: color.name,
  hex: color.hex,
};

async function openEdit() {
  await click("More ▾");
  fireEvent.click(await screen.findByRole("menuitem", { name: "Edit filament" }));
  return dialog(/Edit filament/);
}

async function findColor(form: ReturnType<typeof within>, name = /Cotton White/) {
  enter("Catalog filament", "Example", form);
  fireEvent.click(await form.findByRole("option", { name: /Example PLA/ }));
  fireEvent.click(await form.findByRole("radio", { name }));
}

test("the spool's copied measurements are not replaced by catalog results", async () => {
  await detail(spool, { [`GET ${filamentPath}`]: { body: catalogReply } });
  const sheet = within(await screen.findByRole("region", { name: "Datasheet" }));
  expect(sheet.getByText("55 MPa", { exact: true }).textContent).toBe("55 MPa");
  expect(sheet.queryByText("52 MPa", { exact: true })).toBeNull();
  expect((await sheet.findByRole("link", { name: "Data sheet" })).getAttribute("href")).toBe(
    "https://example.com/polyterra.pdf",
  );
});

test("a missing catalog filament does not hide the spool's copied measurements", async () => {
  await detail();
  const sheet = within(await screen.findByRole("region", { name: "Datasheet" }));
  expect(sheet.getByText("55 MPa", { exact: true }).textContent).toBe("55 MPa");
  expect(sheet.queryByRole("link", { name: "Data sheet" })).toBeNull();
});

test("a custom spool can edit its own values and has no catalog restore control", async () => {
  await detail(custom, { [`GET ${detailsPath}`]: { body: { ...details, custom: true } } });
  await screen.findByRole("heading", { name: "Aqua Blue" });
  expect(screen.queryByRole("link", { name: "Example PLA" })).toBeNull();
  await click("Edit filament");
  const form = await dialog(/Edit filament/);
  expect(await form.findByLabelText("Bed")).toHaveProperty("value", "24–40 °C");
  expect(form.queryByRole("button", { name: "Use the catalog’s" })).toBeNull();
});

test("a linked spool can use the catalog's value again", async () => {
  const { api } = await detail(spool, { [`GET ${detailsPath}`]: { body: details } });
  const form = await openEdit();
  expect(await form.findByLabelText("Bed")).toHaveProperty("value", "24–40 °C");
  await click("Use the catalog’s", form);
  await waitFor(() => expect(form.getByLabelText("Bed")).toHaveProperty("value", "25–60 °C"));
  let received: unknown;
  api.route(`PATCH ${detailsPath}`, ({ body }) => {
    received = body;
    return { body: spool };
  });
  submit("Save", form);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(received).toEqual({ "filament.bed": null });
});

test("an unavailable filament editor can be dismissed; More supports Escape and Add another", async () => {
  await detail(spool);
  const unavailable = await openEdit();
  await unavailable.findByRole("alert");
  await click("Cancel", unavailable);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  await click("More ▾");
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menu") === null).toBe(true));
  await click("More ▾");
  const option = await screen.findByRole("menuitem", { name: "Add another like this" });
  fireEvent.click(option);
  await waitFor(() =>
    expect(`${window.location.pathname}${window.location.search}`).toBe(`/filament/spools/new?like=${code}`),
  );
});

test("a refused Edit filament save keeps the typed value available for correction", async () => {
  await detail(spool, {
    [`GET ${detailsPath}`]: { body: details },
    [`PATCH ${detailsPath}`]: { status: 422, body: { error: "Value cannot be saved" } },
  });
  const editor = await openEdit();
  await editor.findByLabelText("Nozzle");
  enter("Nozzle", "195–218 °C", editor);
  submit("Save", editor);
  await editor.findByRole("alert");
  expect(editor.getByLabelText("Nozzle")).toHaveProperty("value", "195–218 °C");
});

test("a custom suggestion keeps the chosen side and links the same spool", async () => {
  let received: unknown;
  const { api } = await detail(custom, { [suggestionRoute]: { body: suggestion } });
  api.route(linkRoute, ({ body }) => {
    received = body;
    api.route(`GET ${path}`, { body: matched });
    return { body: { spools: [matched] } };
  });
  await click("Review and link");
  const form = await dialog(/Link .* to the catalog/);
  const values = within(form.getByRole("radiogroup", { name: "Bed" }));
  fireEvent.click(values.getByRole("radio", { name: "24–40 °C" }));
  submit("Link", form);
  await screen.findByRole("heading", { name: "Cotton White" });
  expect(received).toEqual({
    color_id: cotton.id,
    spools: [code],
    choices: [{ key: "filament.bed", spool: { min: 24, max: 40 }, catalog: { min: 25, max: 60 }, keep: "spool" }],
  });
});

test("a late suggestion leaves manual linking on the color the person picked", async () => {
  const pending = Promise.withResolvers<{ body: Suggestion }>();
  const { api } = await detail(custom, {
    [suggestionRoute]: ({ query }) => (query ? { body: suggestion } : pending.promise),
    [`GET ${catalog}`]: { body: page([card(filament.id, "PLA", { brand: "Example" })]) },
    [`GET ${filamentPath}`]: { body: catalogReply },
  });
  await click("Link to the catalog");
  const search = await dialog(/Link spool/);
  await findColor(search);
  pending.resolve({ body: { ...suggestion, color: { ...color, name: "Late color" } } });
  await screen.findByRole("region", { name: /Now in the catalog: .*Late color/ });
  submit("Next", search);
  const shown = await dialog(/Cotton White/);
  api.route(linkRoute, { status: 409, body: { error: "Catalog changed" } });
  submit("Link", shown);
  await shown.findByRole("alert");
});

test("Cancel during Next does not reopen an old catalog comparison", async () => {
  const pending = Promise.withResolvers<{ body: Suggestion }>();
  const started = Promise.withResolvers<void>();
  await detail(custom, {
    [suggestionRoute]: ({ query }) => {
      if (!query) return { body: null };
      started.resolve();
      return pending.promise;
    },
    [`GET ${catalog}`]: { body: page([card(filament.id, "PLA", { brand: "Example" })]) },
    [`GET ${filamentPath}`]: { body: catalogReply },
  });
  await click("Link to the catalog");
  const search = await dialog(/Link spool/);
  await findColor(search);
  submit("Next", search);
  await started.promise;
  await click("Cancel", search);
  pending.resolve({ body: suggestion });
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
});

test("changing the search color during Next cannot show the earlier comparison", async () => {
  const slow = Promise.withResolvers<{ body: Suggestion }>();
  const started = Promise.withResolvers<void>();
  const other = { ...suggestion, color: { ...color, id: "other", name: "Other color" } };
  await detail(custom, {
    [suggestionRoute]: ({ query }) => {
      const chosen = new URLSearchParams(query).get("color");
      if (chosen === color.id) {
        started.resolve();
        return slow.promise;
      }
      return { body: chosen === "other" ? other : null };
    },
    [`GET ${catalog}`]: { body: page([card(filament.id, "PLA", { brand: "Example" })]) },
    [`GET ${filamentPath}`]: { body: catalogReply },
  });
  await click("Link to the catalog");
  const search = await dialog(/Link spool/);
  await findColor(search);
  submit("Next", search);
  await started.promise;
  fireEvent.click(search.getByRole("radio", { name: /Other color/ }));
  await waitFor(() => expect(search.getByRole("button", { name: "Next" })).toHaveProperty("disabled", false));
  slow.resolve({ body: suggestion });
  submit("Next", search);
  await dialog(/Other color/);
  expect(screen.queryByRole("dialog", { name: /Cotton White/ })).toBeNull();
});

test("link search with no result does not offer Start blank", async () => {
  await detail(custom, { [suggestionRoute]: { body: null }, [`GET ${catalog}`]: { body: page([]) } });
  await click("Link to the catalog");
  const search = await dialog(/Link spool/);
  enter("Catalog filament", "Not a filament", search);
  await search.findByRole("status");
  expect(search.queryByRole("button", { name: /Start blank/ })).toBeNull();
  expect(search.getByRole("button", { name: "Next" })).toHaveProperty("disabled", true);
});

test("a deep link can choose one likely match without changing the code", async () => {
  let received: unknown;
  const { api } = await detail(
    unchosen,
    {
      [choicesRoute]: { body: { name: "Invoice Blue", candidates: [candidate], attribution: null } },
    },
    { attributes: { search: "?choose" } },
  );
  api.route(linkRoute, ({ body }) => {
    received = body;
    api.route(`GET ${path}`, { body: matched });
    return { body: { spools: [matched] } };
  });
  const editor = await dialog("Choose filament");
  await click("Select Example PLA · Cotton White", editor);
  await screen.findByRole("region", { name: "Filament matched" });
  expect(screen.getByLabelText("Spool code").getAttribute("value")).toBe(code);
  expect(received).toEqual({ color_id: cotton.id, spools: [code] });
});

test("a matching roll can still find another, and the chooser cannot close while saving", async () => {
  const saved = Promise.withResolvers<{ status: number; body: { error: string } }>();
  await detail(unchosen, {
    [choicesRoute]: { body: { name: "Invoice Blue", candidates: [candidate], attribution: null } },
    [linkRoute]: () => saved.promise,
  });
  await click("Choose filament");
  const form = await dialog("Choose filament");
  await click("Find another in the catalog", form);
  expect(await form.findByRole("combobox", { name: "Catalog filament" })).toBeInstanceOf(HTMLInputElement);
  await click("Select Example PLA · Cotton White", form);
  await waitFor(() => expect(form.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true));
  saved.resolve({ status: 409, body: { error: "The catalog changed" } });
  await form.findByRole("alert");
  await click("Cancel", form);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
});

test("a removed spool never opens Choose filament, even with a chooser deep link", async () => {
  const removed = { ...unchosen, archived_at: spool.added_at, removed_at: spool.added_at };
  await detail(removed, {}, { attributes: { search: "?choose" } });
  await screen.findByRole("region", { name: "Removed" });
  expect(screen.queryByRole("dialog", { name: "Choose filament" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Choose filament" })).toBeNull();
});

test("a refusal to read matches still lets the person choose a catalog color", async () => {
  await detail(unchosen, {
    [choicesRoute]: { status: 422, body: { error: "No matches were read" } },
    [`GET ${catalog}`]: { body: page([card(filament.id, "PLA", { brand: "Example" })]) },
    [`GET ${filamentPath}`]: { body: catalogReply },
    [linkRoute]: { body: { spools: [] } },
  });
  await click("Choose filament");
  const form = await dialog("Choose filament");
  await form.findByRole("alert");
  await findColor(form);
  await click("Choose", form);
  await waitFor(() =>
    expect(form.getAllByRole("alert").map((node) => node.getAttribute("data-error"))).toEqual([null, "spool_gone"]),
  );
});
