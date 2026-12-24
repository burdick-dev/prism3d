import { afterEach, expect, test } from "bun:test";
import { mount, open, screen, waitFor, within } from "../../../__tests__/fixture";
import { amareloPage, charcoalPage, polyterra } from "../../../catalog/__tests__/fixtures";
import type { ColorPage } from "../../../data/catalog";
import { listed, shelf } from "../../../my-spools/__tests__/fixtures";

afterEach(() => document.body.replaceChildren());

const id = "polyterra-black";
const filament = polyterra.filament.id;
const DETAIL = `GET /api/filament/catalog/filaments/${filament}`;
const COLOR = `GET /api/filament/catalog/colors/${id}`;
const SHELF = "GET /api/filament/spools";
const color = charcoalPage.color;
const mine = {
  ...shelf,
  groups: [{ filament: shelf.groups[0]?.filament ?? null, spools: [listed("G7QXA", "Charcoal Black", { color })] }],
};

const amarelo = `GET /api/filament/catalog/colors/${amareloPage.color.id}`;
const showAmarelo = (body: typeof amareloPage) =>
  mount(
    "filament-color-detail",
    { [amarelo]: { body }, [SHELF]: { body: shelf } },
    { attributes: { "record-id": amareloPage.color.id } },
  );

test.each([
  ["approximate", null, "#FF8C00", "#FF8C00"],
  ["unknown", null, undefined, ""],
  ["sourced", "#1B1B1B", "#FF8C00", "#1B1B1B"],
] as const)("a %s swatch stays separate from measured color data and the label", async (kind, hex, fallback, fill) => {
  const body: ColorPage = {
    ...charcoalPage,
    color: { ...color, hex, hexes: [], lab: null },
    ...(fallback ? { approximate_swatch: fallback } : {}),
  };
  await mount(
    "filament-color-detail",
    { [COLOR]: { body }, [SHELF]: { body: shelf } },
    {
      attributes: { "record-id": id },
    },
  );
  const details = await screen.findByRole("region", { name: "Color" });
  const preview = details.querySelector<HTMLElement>("[data-swatch]");
  expect(preview?.dataset["swatch"]).toBe(kind);
  expect(preview?.querySelector<HTMLElement>(".color-block")?.style.background).toBe(fill);
  expect(
    screen.getByRole("heading", { level: 1 }).closest("header")?.querySelector<HTMLElement>(".swatch")?.style
      .background,
  ).toBe(fill || "var(--sunken)");
  const values = within(details).getAllByRole("definition");
  expect(values[0]?.querySelector(".value")?.textContent).toBe(hex ? "27, 27, 27" : "—");
  expect(values[1]?.querySelector(".value")?.textContent).toBe("—");
  const label = within(await screen.findByRole("region", { name: "Catalog label" }));
  expect(label.getByRole("link", { name: "View" }).getAttribute("href")).toBe(
    `/api/filament/labels/colors/${id}.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=td`,
  );
});

test("a translated color heading also exposes the manufacturer's original name", async () => {
  await showAmarelo(amareloPage);
  const heading = await screen.findByRole("heading", { level: 1, name: "Yellow" });
  const description = document.getElementById(heading.getAttribute("aria-describedby") ?? "");
  expect(description?.contains(screen.getByText("Amarelo", { exact: true }))).toBe(true);
});

test.each([undefined, "Amarelo"])("no distinct translation (%p) shows the original just once", async (translation) => {
  const { localized_name: _, ...original } = amareloPage;
  await showAmarelo(translation === undefined ? original : { ...original, localized_name: translation });
  const heading = await screen.findByRole("heading", { level: 1, name: "Amarelo" });
  expect(heading.hasAttribute("aria-describedby")).toBe(false);
  expect(screen.getAllByText("Amarelo", { exact: true })).toEqual([heading]);
});

test("a translated color still previews and opens the label for its canonical color ID without a locale", async () => {
  await showAmarelo(amareloPage);
  await screen.findByRole("heading", { level: 1, name: "Yellow" });
  const card = within(await screen.findByRole("region", { name: "Catalog label" }));
  const preview = card.getByRole("img", { name: "Catalog label preview" });
  expect(preview.getAttribute("src")).toBe(
    "/api/filament/labels/colors/fixture-amarelo.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=td&v=0",
  );
  expect(card.getByRole("link", { name: "View" }).getAttribute("href")).toBe(
    "/api/filament/labels/colors/fixture-amarelo.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=td",
  );
});

test("a color on its filament's page opens it, with its swatches and codes and their catalogs", async () => {
  const { user } = await open(`/filament/catalog/${filament}`, {
    [DETAIL]: { body: polyterra },
    [COLOR]: { body: charcoalPage },
    [SHELF]: { body: mine },
  });
  await user.click(await screen.findByRole("link", { name: "Charcoal Black" }));
  const heading = await screen.findByRole("heading", { level: 1, name: "Charcoal Black" });
  await waitFor(() => expect(document.activeElement).toBe(heading));
  expect(window.location.pathname).toBe(`/filament/catalog/colors/${id}`);
  expect(screen.getByRole("link", { name: "Add a spool" }).getAttribute("href")).toBe(
    `/filament/spools/new?filament=${filament}&color=${id}`,
  );
  const details = within(screen.getByRole("region", { name: "Color" }));
  expect(
    details.getByText("Transmission distance (TD) describes how far light passes through the filament."),
  ).not.toBeNull();
  expect(details.getAllByRole("term").map((term) => term.textContent)).toEqual([
    "RGB",
    "Lab",
    "Transmission distance (TD)",
    "RAL",
    "Pantone",
    "Traits",
  ]);
  expect(details.queryByRole("img")).toBeNull();
});

test("shows each size's codes, your spools of the color, and its nozzle and bed", async () => {
  const { user } = await open(`/filament/catalog/colors/${id}`, {
    [DETAIL]: { body: polyterra },
    [COLOR]: { body: charcoalPage },
    [SHELF]: { body: mine },
  });
  const product = within(await screen.findByRole("region", { name: "Product details" }));
  expect(product.getAllByRole("cell").map((cell) => cell.textContent?.trim())).toEqual([
    "PA02001",
    "6938936716204",
    "145 g",
    "PA02101",
    "—",
    "—",
  ]);
  expect(product.getByRole("link", { name: "Buy at 3DJake ↗" }).getAttribute("href")).toBe(
    "https://example.com/jake/black",
  );
  const yours = within(await screen.findByRole("region", { name: "Your spools of this color" }));
  expect(yours.getAllByRole("listitem")).toHaveLength(1);
  expect(yours.getByRole("link", { name: "Charcoal Black" }).getAttribute("href")).toBe("/filament/spools/G7QXA");
  const settings = within(screen.getByRole("region", { name: "Print settings" }));
  expect(settings.getAllByRole("term").map((term) => term.textContent)).toEqual(["Nozzle", "Bed"]);
  await user.click(settings.getByRole("link", { name: "All settings on PolyTerra PLA →" }));
  expect(window.location.pathname).toBe(`/filament/catalog/${filament}`);
});

test("a color you have no spools of shows no spools card, and its back link opens the filament", async () => {
  const { user } = await open(`/filament/catalog/colors/${id}`, {
    [COLOR]: { body: { ...charcoalPage, owned: 0 } },
    [SHELF]: { body: shelf },
  });
  await screen.findByRole("region", { name: "Catalog label" });
  expect(screen.queryByRole("region", { name: "Your spools of this color" })).toBeNull();
  await user.click(screen.getByRole("link", { name: "← PolyTerra PLA" }));
  expect(window.location.pathname).toBe(`/filament/catalog/${filament}`);
});

test("a color the catalog does not have says so", async () => {
  await mount("filament-color-detail", {}, { attributes: { "record-id": "gone" } });
  await screen.findByRole("heading", { name: "Color not found" });
  expect(screen.getByRole("link", { name: "← Catalog" }).getAttribute("href")).toBe("/filament/catalog");
});

test("Print label focuses the file type in the published catalog label", async () => {
  const { user } = await mount(
    "filament-color-detail",
    { [COLOR]: { body: charcoalPage }, [SHELF]: { body: shelf } },
    {
      attributes: { "record-id": id },
    },
  );
  const card = within(await screen.findByRole("region", { name: "Catalog label" }));
  await user.click(screen.getByRole("button", { name: "Print label" }));
  expect(document.activeElement).toBe(card.getByRole("combobox", { name: "File type" }));
});

test("a late answer from the previous color does not replace the current color", async () => {
  const pending = Promise.withResolvers<{ body: unknown }>();
  const { element } = await mount(
    "filament-color-detail",
    {
      [COLOR]: () => pending.promise,
      "GET /api/filament/catalog/colors/polyterra-white": {
        body: { ...charcoalPage, color: polyterra.filament.colors[1] },
      },
      [SHELF]: { body: shelf },
    },
    { attributes: { "record-id": id } },
  );
  await screen.findByRole("status");
  element.setAttribute("record-id", "polyterra-white");
  await screen.findByRole("heading", { level: 1, name: "Cotton White" });
  pending.resolve({ body: charcoalPage });
  await pending.promise;
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Cotton White");
});
