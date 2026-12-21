import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { today } from "../add-spool/form";
import { FilamentApp } from "../app";
import { MY_SPOOLS, rememberSearch } from "../data/remembered-search";
import { custom4, values4, values12 } from "./custom-fixtures";
import { card, page, polyterra } from "./fixtures";
import { shelf, spool12 } from "./spool-fixtures";

const ADDED = { status: 201, body: { spools: [{ id: "spool-32", code: "W3HNK" }] } };

function open(path: string, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({
    "GET /api/filament/catalog/filaments": ({ query }) => {
      if (query.includes("q=boom")) return { status: 500 };
      return { body: query.includes("q=zzz") ? page([], 0) : page([card("polymaker-polyterra-pla", "PolyTerra PLA")]) };
    },
    "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
    "GET /api/filament/spools": { body: shelf },
    "GET /api/filament/spools/K7Q2M": { body: spool12 },
    "GET /api/filament/spools/K7Q2M/details": { body: values12 },
    "GET /api/filament/spools/D4GKR": { body: custom4 },
    "GET /api/filament/spools/D4GKR/details": { body: values4 },
    "POST /api/filament/spools": ADDED,
    "GET /api/filament/spools/W3HNK": { body: { ...custom4, code: "W3HNK" } },
    ...routes,
  });
  render(<FilamentApp />);
  return api;
}

const field = (name: string) => screen.getByRole("textbox", { name }) as HTMLInputElement;
const sent = (api: ReturnType<typeof fakeApi>) => api.sent("POST", "/api/filament/spools")[0]?.body;

describe("adding a custom spool", () => {
  test("from a catalog filament: everything copied, the color typed", async () => {
    const user = userEvent.setup();
    rememberSearch(MY_SPOOLS, "?brand=Sunlu");
    const api = open("/filament/spools/new?custom");

    expect(await screen.findByRole("heading", { level: 1, name: "Add a custom spool" })).toBeTruthy();
    expect(screen.getByRole("radio", { name: /A catalog filament/ })).toHaveProperty("checked", true);
    await user.type(screen.getByRole("combobox", { name: "Catalog filament" }), "polyterra");
    await user.click(await screen.findByRole("option", { name: /PolyTerra PLA/ }));

    expect((await screen.findByRole("textbox", { name: "Brand" })) as HTMLInputElement).toHaveProperty(
      "value",
      "Polymaker",
    );
    expect(field("Product").value).toBe("PolyTerra PLA");
    expect(field("Place").value).toBe("Holding");
    expect(field("Diameter").value).toBe("1.75 mm");
    expect(
      screen.getByText("Empty spool 145 g, from Polymaker PolyTerra PLA. Change it if yours differs."),
    ).toBeTruthy();
    await user.type(field("Color name"), "Dark Gray");
    await user.type(field("Hex"), "4a4a4a");
    await user.click(screen.getByRole("button", { name: /More details/ }));
    await user.clear(field("Bed"));
    await user.type(field("Bed"), "50-60");
    expect(field("Tensile strength, X-Y").value).toBe("52 MPa");
    expect(screen.queryByRole("textbox", { name: "Tensile strength, Z" })).toBeTruthy();
    expect(screen.queryByRole("textbox", { name: "Vicat softening" })).toBeNull();
    const all = polyterra.filament.datasheet.length;
    await user.click(screen.getByRole("button", { name: `Show all ${all} ▸` }));
    expect(field("Vicat softening").value).toBe("61 °C");
    await user.clear(field("Tensile strength, X-Y"));
    await user.type(field("Tensile strength, X-Y"), "48");
    expect((screen.getByRole("combobox", { name: "Catalog filament" }) as HTMLInputElement).value).toBe(
      "Polymaker PolyTerra PLA",
    );
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("heading", { level: 1, name: "Dark Gray" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "← My spools" }).getAttribute("href")).toBe("/filament/spools");
    expect(sent(api)).toEqual({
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
});

describe("adding a custom spool from nothing or from a spool", () => {
  test("blank, when the catalog has nothing that fits, and the service's refusal shown", async () => {
    const user = userEvent.setup();
    const api = open("/filament/spools/new?custom", {
      "POST /api/filament/spools": { status: 422, body: { error: "A spool needs a material." } },
    });
    await user.type(await screen.findByRole("combobox", { name: "Catalog filament" }), "zzz");
    expect(await screen.findByText(/No catalog filament matches/)).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Start blank" }));

    expect(screen.getByRole("radio", { name: /Blank/ })).toHaveProperty("checked", true);
    await user.type(await screen.findByRole("textbox", { name: "Brand" }), "Acme");
    await user.type(field("Product"), "Matte");
    await user.type(field("Color name"), "Moss");
    await user.type(field("TD"), "3.2");
    await user.type(field("Starting weight"), "750");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByText("A spool needs a material.")).toBeTruthy();
    expect(sent(api)).toEqual({
      count: 1,
      starting_weight_grams: 750,
      bought_as: "spool",
      bought_on: today(),
      size: { weight: 750, diameter: 1.75, refill: false },
      custom: {
        from: null,
        values: { brand: "Acme", "filament.name": "Matte", "color.name": "Moss", "color.transmission_distance": 3.2 },
      },
    });
  });

  test("from one of your spools: its values, size and how it was bought", async () => {
    const user = userEvent.setup();
    const api = open("/filament/spools/new?custom");
    await user.click(await screen.findByRole("radio", { name: /One of your spools/ }));
    const choice = await screen.findByRole("combobox", { name: "Your spool" });
    await within(choice).findByRole("option", { name: /Aqua Blue · K7Q2M/ });
    await user.selectOptions(choice, "K7Q2M");

    await user.click(await screen.findByRole("button", { name: /More details/ }));
    expect(field("Bed").value).toBe("50–60 °C");
    expect(field("Color name").value).toBe("Aqua Blue");
    await user.clear(field("Color name"));
    await user.type(field("Color name"), "Aqua Mist");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(sent(api)).toMatchObject({
      starting_weight_grams: 1000,
      bought_as: "spool",
      size: { weight: 1000, diameter: 1.75, refill: false },
      custom: { from: { spool: "K7Q2M" }, values: { "color.name": "Aqua Mist" } },
    });
  });
});

describe("Add a custom spool's label and catalog filament field", () => {
  test("the label previews what is typed, and Save and print label opens the new spool's", async () => {
    const user = userEvent.setup();
    const tab = { location: { href: "" }, close: () => undefined };
    const real = window.open;
    window.open = (() => tab) as unknown as typeof window.open;
    try {
      open("/filament/spools/new?custom");
      await user.click(await screen.findByRole("radio", { name: /Blank/ }));
      await user.type(await screen.findByRole("textbox", { name: "Brand" }), "Acme");
      await user.type(field("TD"), "x");
      const preview = screen.getByRole("img", { name: "Label preview" });
      expect(
        screen.getByText("40 × 30 mm · Nozzle, Bed, Dry, Chamber. Change the layout on the spool page."),
      ).toBeTruthy();
      const query = new URLSearchParams(preview.getAttribute("src")?.split("?")[1]);
      // A value that cannot be read yet is left out of the preview, not refused.
      expect(JSON.parse(query.get("custom") ?? "")).toEqual({ from: null, values: { brand: "Acme" } });
      await user.clear(field("TD"));
      await user.type(field("Product"), "Matte");
      await user.type(field("Material"), "PLA");
      await user.type(field("Color name"), "Moss");
      await user.type(field("Starting weight"), "750");
      await user.click(screen.getByRole("button", { name: "Save and print label" }));
      expect(await screen.findByRole("heading", { level: 1, name: "Dark Gray" })).toBeTruthy();
      expect(tab.location.href).toStartWith("/api/filament/labels/spools/W3HNK.png?");
    } finally {
      window.open = real;
    }
  });

  test("a search the catalog cannot answer offers to start blank", async () => {
    const user = userEvent.setup();
    open("/filament/spools/new?custom");
    await user.type(await screen.findByRole("combobox", { name: "Catalog filament" }), "boom");
    expect(await screen.findByRole("button", { name: "Start blank" })).toBeTruthy();
  });

  test("the catalog filament field is a combobox the keys work", async () => {
    const user = userEvent.setup();
    open("/filament/spools/new?custom");
    const combo = await screen.findByRole("combobox", { name: "Catalog filament" });
    await user.type(combo, "poly");
    expect(await screen.findByRole("listbox", { name: "Catalog filaments" })).toBeTruthy();
    expect(combo.getAttribute("aria-expanded")).toBe("true");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    await user.type(combo, "terra");
    await screen.findByRole("option", { name: /PolyTerra PLA/, selected: true });
    await user.keyboard("{ArrowDown}{ArrowUp}{Enter}");
    expect(await screen.findByRole("textbox", { name: "Brand" })).toBeTruthy();
    expect((combo as HTMLInputElement).value).toBe("Polymaker PolyTerra PLA");
  });
});

describe("adding another like this", () => {
  test("a custom spool opens Add a custom spool filled from it, seller and price too", async () => {
    const user = userEvent.setup();
    const api = open("/filament/spools/new?like=D4GKR");

    expect(await screen.findByRole("heading", { level: 1, name: "Add a custom spool" })).toBeTruthy();
    expect(((await screen.findByRole("textbox", { name: "Brand" })) as HTMLInputElement).value).toBe("ELEGOO");
    expect(field("Purchased from").value).toBe("Elegoo store");
    expect(field("Price").value).toBe("19.99");
    expect(field("Lot").value).toBe("");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(sent(api)).toMatchObject({
      seller: "Elegoo store",
      price: 19.99,
      custom: { from: { spool: "D4GKR" }, values: {} },
    });
  });

  test("a code typed in lower case starts from that spool, kept in capitals", async () => {
    const user = userEvent.setup();
    // The service answers a code in either case.
    const api = open("/filament/spools/new?like=d4gkr", {
      "GET /api/filament/spools/d4gkr": { body: custom4 },
      "GET /api/filament/spools/d4gkr/details": { body: values4 },
    });

    expect(await screen.findByRole("heading", { level: 1, name: "Add a custom spool" })).toBeTruthy();
    expect(((await screen.findByRole("textbox", { name: "Purchased from" })) as HTMLInputElement).value).toBe(
      "Elegoo store",
    );
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(sent(api)).toMatchObject({ seller: "Elegoo store", custom: { from: { spool: "D4GKR" } } });
  });

  test("a linked spool opens Add a spool of its color, filled from it and its order number, keeping its own values", async () => {
    const user = userEvent.setup();
    const black = {
      ...spool12,
      color: { ...spool12.color, id: "polyterra-black" },
      order_number: "112-4471",
    } as typeof spool12;
    const api = open("/filament/spools/new?like=K7Q2M", { "GET /api/filament/spools/K7Q2M": { body: black } });

    expect(await screen.findByRole("heading", { level: 1, name: "Add a spool" })).toBeTruthy();
    expect(field("Purchased from").value).toBe("Polymaker");
    expect(field("Purchase order number").value).toBe("112-4471");
    expect(field("Price").value).toBe("24.99");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(sent(api)).toMatchObject({
      color_id: "polyterra-black",
      seller: "Polymaker",
      order_number: "112-4471",
      price: 24.99,
      like: "K7Q2M",
    });
  });

  test("a spool no longer there says so", async () => {
    open("/filament/spools/new?like=Z9PVB");
    expect(await screen.findByText("That spool or its color is no longer there to copy.")).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Spool Z9PVB" })).toBeTruthy();
  });
});
