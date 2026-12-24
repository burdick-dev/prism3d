import { afterEach, expect, test } from "bun:test";
import { mount, screen, within } from "../../../__tests__/fixture";
import { noSheet, referenceUrl, sparseSheet } from "../../../catalog/__tests__/datasheet-fixture";
import { result } from "../../../catalog/__tests__/fixtures";
import type { FilamentPage } from "../../../data/catalog";
import { shelf } from "../../../my-spools/__tests__/fixtures";

afterEach(() => document.body.replaceChildren());

const mountSheet = (page: FilamentPage) =>
  mount(
    "filament-filament-detail",
    {
      [`GET /api/filament/catalog/filaments/${page.filament.id}`]: { body: page },
      "GET /api/filament/spools": { body: shelf },
    },
    { attributes: { "record-id": page.filament.id } },
  );

const references = () => screen.findByRole("region", { name: "Material type references" });
const labels = (block: HTMLElement) =>
  within(block)
    .getAllByRole("term")
    .map((term) => term.textContent);

test("a sparse maker sheet links its PDF and shows only missing material properties below the results", async () => {
  await mountSheet(sparseSheet);
  const block = await references();
  const sheet = within(screen.getByRole("region", { name: "Datasheet" }));
  const pdf = sheet.getByRole("link", { name: "Data sheet" });
  expect(pdf.getAttribute("href")).toBe("https://example.test/maker/sheet.pdf");
  expect(pdf.compareDocumentPosition(block)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(sheet.getByRole("cell", { name: "49 MPa" }).compareDocumentPosition(block)).toBe(
    Node.DOCUMENT_POSITION_FOLLOWING,
  );
  expect(labels(block)).toEqual(["Glass transition"]);
  expect(within(block).getByText("54–61 °C").textContent).toBe("54–61 °C");
  expect(within(block).getByRole("link").getAttribute("href")).toBe(referenceUrl);
});

test("without a maker sheet, references still show a catalog value and a source without inventing a maker link", async () => {
  await mountSheet(noSheet);
  const block = await references();
  const sheet = within(screen.getByRole("region", { name: "Datasheet" }));
  expect(sheet.queryByRole("link", { name: "Data sheet" })).toBeNull();
  expect(sheet.queryByRole("table")).toBeNull();
  expect(labels(block)).toEqual(["Density", "Glass transition"]);
  expect(within(block).getByText("1.23 g/cm³").textContent).toBe("1.23 g/cm³");
  const description = document.getElementById(block.getAttribute("aria-describedby") ?? "");
  expect(description?.parentElement).toBe(block);
  expect(description?.textContent?.trim()).not.toBe("");
});

test("a comparable product-specific bound suppresses the last reference without removing the maker PDF", async () => {
  await mountSheet({
    ...sparseSheet,
    filament: {
      ...sparseSheet.filament,
      datasheet: [result("glass_transition", null, 60, "°C", { value: null, high: 60, source: "maker" })],
    },
  });
  const sheet = within(await screen.findByRole("region", { name: "Datasheet" }));
  expect(sheet.getByRole("cell", { name: "≤ 60 °C" }).textContent?.trim()).toBe("≤ 60 °C");
  expect(sheet.getByRole("link", { name: "Data sheet" }).getAttribute("href")).toBe(
    "https://example.test/maker/sheet.pdf",
  );
  expect(sheet.queryByRole("region", { name: "Material type references" })).toBeNull();
});

test("a PDF with no cataloged results still allows sourced references", async () => {
  await mountSheet({ ...sparseSheet, filament: { ...sparseSheet.filament, datasheet: [] } });
  const block = await references();
  expect(labels(block)).toEqual(["Glass transition"]);
  expect(screen.getByRole("link", { name: "Data sheet" }).getAttribute("href")).toBe(
    "https://example.test/maker/sheet.pdf",
  );
});

test("no sheet or sourced values leaves the datasheet absent", async () => {
  const { filament } = noSheet;
  const type = filament.type;
  const value = type?.values.glass_transition;
  if (!type || !value) throw new Error("Expected a sourced glass transition fixture");
  await mountSheet({
    ...noSheet,
    filament: { ...filament, type: { ...type, values: { glass_transition: { ...value, url: null } } } },
  });
  await screen.findByRole("region", { name: "Material" });
  expect(screen.queryByRole("region", { name: "Datasheet" })).toBeNull();
});

test("the table keeps only verified printed directions in their columns and retains each Other specimen", async () => {
  await mountSheet(sparseSheet);
  const sheet = within(await screen.findByRole("region", { name: "Datasheet" }));
  const row = sheet.getByRole("rowheader", { name: "Tensile strength" }).closest("tr");
  if (!row) throw new Error("Expected tensile strength in a table row");
  const [xy, z, other] = within(row).getAllByRole("cell");
  expect(xy?.textContent?.trim()).toBe("49 MPa");
  expect(z?.textContent?.trim()).toBe("31 MPa");
  if (!other) throw new Error("Expected a third result column");
  const entries = ["82 MPa", "63 MPa", "55 MPa"].map((amount) => within(other).getByText(amount).parentElement);
  expect(new Set(entries).size).toBe(3);
  expect(entries.map((entry) => entry?.getAttribute("data-specimen"))).toEqual(["moulded", "unspecified", "annealed"]);
  expect(sheet.getAllByRole("columnheader").map((header) => header.textContent?.trim())).toEqual([
    "Mechanical",
    "Printed X–Y",
    "Printed Z",
    "Other",
  ]);
});
