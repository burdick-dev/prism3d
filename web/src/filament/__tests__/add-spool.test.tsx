import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { today } from "../add-spool/form";
import { FilamentApp } from "../app";
import { MY_SPOOLS, rememberSearch } from "../data/remembered-search";
import { charcoalPage, polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

const FILAMENT = "GET /api/filament/catalog/filaments/polymaker-polyterra-pla";
const ADD = "/filament/spools/new?filament=polymaker-polyterra-pla&color=polyterra-black";

/** The tab Save and print label opens, standing in for the browser's. */
function fakeTab() {
  const tab = { location: { href: "" }, closed: false, close: () => void Object.assign(tab, { closed: true }) };
  const opened: unknown[][] = [];
  const real = window.open;
  window.open = ((...args: unknown[]) => {
    opened.push(args);
    return tab;
  }) as typeof window.open;
  return {
    tab,
    opened,
    restore: () => {
      window.open = real;
    },
  };
}

const PRINTED = "/api/filament/labels/spools/K7Q2M.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber";

function open(path: string, add: { status: number; body: unknown } = { status: 201, body: {} }) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({
    [FILAMENT]: { body: polyterra },
    "GET /api/filament/catalog/colors/polyterra-black": { body: charcoalPage },
    "POST /api/filament/spools": add,
    "GET /api/filament/spools/K7Q2M": { body: spool12 },
    "GET /api/filament/spools": {
      body: {
        attribution: null,
        counts: { spools: 0, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
        groups: [],
      },
    },
  });
  render(<FilamentApp />);
  return api;
}

describe("adding a spool", () => {
  test("a color's page opens the form for it, filled from the catalog", async () => {
    const user = userEvent.setup();
    open("/filament/catalog/colors/polyterra-black");

    await user.click(await screen.findByRole("link", { name: "Add a spool" }));
    const heading = await screen.findByRole("heading", { level: 1, name: "Add a spool" });
    await waitFor(() => expect(document.activeElement).toBe(heading));
    expect(
      screen.getByText("Polymaker PolyTerra PLA in Charcoal Black, from the Open Filament Database."),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "1 kg", pressed: true })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Spool", pressed: true })).toBeTruthy();
    expect(screen.getByText("Empty spool 145 g, from the catalog. Change it if yours differs.")).toBeTruthy();
    expect((screen.getByRole("textbox", { name: "Starting weight" }) as HTMLInputElement).value).toBe("1000 g");
    expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "Holding");
    expect((screen.getByLabelText("Purchased on") as HTMLInputElement).value).toBe(today());
    expect(screen.queryByText(/its own code|links it to the slot/)).toBeNull();
  });

  test("saving sends the spool and opens it", async () => {
    const user = userEvent.setup();
    rememberSearch(MY_SPOOLS, "?brand=Sunlu");
    const api = open(ADD, { status: 201, body: { spools: [{ id: "spool-12", code: "K7Q2M" }] } });

    await user.type(await screen.findByRole("textbox", { name: "Price" }), "$24.99");
    await user.type(screen.getByRole("textbox", { name: "Purchased from" }), "Polymaker");
    await user.type(screen.getByRole("textbox", { name: "Purchase order number" }), " 112-4471 ");
    await user.type(screen.getByRole("textbox", { name: "Lot" }), "PM2411-07");
    await user.type(screen.getByRole("textbox", { name: "NFC tag" }), "04:A2:5B");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    expect(window.location.pathname).toBe("/filament/spools/K7Q2M");
    // My spools' old filters would hide the spool just added, so the way back shows every spool.
    expect(screen.getByRole("link", { name: "← My spools" }).getAttribute("href")).toBe("/filament/spools");
    expect(api.sent("POST", "/api/filament/spools")[0]?.body).toEqual({
      color_id: "polyterra-black",
      count: 1,
      starting_weight_grams: 1000,
      bought_as: "spool",
      empty_spool_weight_grams: 145,
      price: 24.99,
      currency: "USD",
      seller: "Polymaker",
      order_number: "112-4471",
      size: { weight: 1000, diameter: 1.75, refill: false },
      bought_on: today(),
      lot: "PM2411-07",
      nfc_tag: "04:A2:5B",
    });
  });

  test("a refill has no spool of its own, and several go to my spools", async () => {
    const user = userEvent.setup();
    const added = ["K7Q2M", "B3XR9", "C4ZNQ"].map((code) => ({ id: `spool-${code}`, code }));
    const api = open(ADD, { status: 201, body: { spools: added } });

    await user.click(await screen.findByRole("button", { name: "Refill" }));
    expect(screen.queryByText("Empty spool 145 g, from the catalog. Change it if yours differs.")).toBeNull();
    const count = screen.getByRole("textbox", { name: "How many" });
    await user.clear(count);
    await user.type(count, "3");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByText("You have no spools yet.")).toBeTruthy();
    expect(window.location.pathname).toBe("/filament/spools");
    const sent = api.sent("POST", "/api/filament/spools")[0]?.body as Record<string, unknown>;
    expect(sent["count"]).toBe(3);
    expect(sent["bought_as"]).toBe("refill");
    expect("empty_spool_weight_grams" in sent).toBe(false);
    expect(sent["size"]).toEqual({ weight: 1000, diameter: 1.75, refill: true });
  });

  test("a refusal is shown in the service's words, and a bad count is caught first", async () => {
    const user = userEvent.setup();
    const api = open(ADD, { status: 409, body: { error: "That NFC tag is already on another spool." } });

    const count = await screen.findByRole("textbox", { name: "How many" });
    await user.clear(count);
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).textContent).toBe("How many must be a whole number, 1 or more.");
    expect(api.sent("POST", "/api/filament/spools")).toHaveLength(0);

    await user.type(count, "1");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toBe("That NFC tag is already on another spool."),
    );
    expect(window.location.pathname).toBe("/filament/spools/new");
  });

  test("Change goes back to the filament to choose another color", async () => {
    const user = userEvent.setup();
    open(ADD);

    const card = await screen.findByRole("region", { name: "Filament" });
    await user.click(within(card).getByRole("link", { name: "Change" }));
    expect(await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" })).toBeTruthy();
  });
});

describe("the label a new spool gets", () => {
  test("the label it will get is previewed, and Save and print label opens it once saved", async () => {
    const user = userEvent.setup();
    const { tab, opened, restore } = fakeTab();
    try {
      const api = open(ADD, { status: 201, body: { spools: [{ id: "spool-12", code: "K7Q2M" }] } });
      const card = await screen.findByRole("region", { name: "Label" });
      const preview = within(card).getByRole("img", { name: "Label preview" }) as HTMLImageElement;
      expect(preview.getAttribute("src")).toBe("/api/filament/labels/new/spool.png?color=polyterra-black&grams=1000");
      expect(
        within(card).getByText(/40 × 30 mm · Nozzle, Bed, Dry, Chamber\. Change the layout on the spool page\./),
      ).toBeTruthy();
      await user.clear(screen.getByRole("textbox", { name: "Starting weight" }));
      await user.type(screen.getByRole("textbox", { name: "Starting weight" }), "750");
      expect(preview.getAttribute("src")).toEndWith("grams=750");

      await user.click(screen.getByRole("button", { name: "Save and print label" }));
      expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
      expect(api.sent("POST", "/api/filament/spools")).toHaveLength(1);
      expect(opened).toEqual([["", "_blank"]]);
      expect(tab.location.href).toBe(PRINTED);
    } finally {
      restore();
    }
  });

  test("a refused Save and print label closes the tab it opened", async () => {
    const user = userEvent.setup();
    const { tab, restore } = fakeTab();
    try {
      open(ADD, { status: 422, body: { error: "That color is not in the catalog." } });
      await user.click(await screen.findByRole("button", { name: "Save and print label" }));
      expect(await screen.findByText("That color is not in the catalog.")).toBeTruthy();
      expect(tab.closed).toBe(true);
    } finally {
      restore();
    }
  });
});

describe("a color that is not there", () => {
  test("an unknown color is not found", async () => {
    open("/filament/spools/new?filament=polymaker-polyterra-pla&color=nope");

    expect(await screen.findByRole("heading", { level: 1, name: "Color not found" })).toBeTruthy();
  });
});
