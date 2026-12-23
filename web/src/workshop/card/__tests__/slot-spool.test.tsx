import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../../__tests__/as-admin";
import { fakeApi } from "../../../__tests__/fake-api";
import { inComposition } from "../../../__tests__/lit-document";
import { printer, x1cModel } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { Printer, Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";
import { stock } from "./spool-api";

const TAG = "A1B2C3D4E5F60718293A4B5C6D7E8F90";

const orange: Slot = {
  index: 3,
  loaded: true,
  material: "PLA",
  color: "#FF6A13",
  unit: 0,
  remaining: 80,
  filament: {
    name: "PLA Basic",
    color_name: "Orange",
    id: "GFA00",
    nozzle_min: 190,
    nozzle_max: 230,
    k: 0.02,
    brand: "Bambu Lab",
    cataloged: true,
  },
  tag: { kind: "bambu_rfid", value: TAG },
};

const place = { code: "place-a", name: "H2D Workshop A", position: 3 };
const monitoring = { model: x1cModel, bambu_controls: "monitoring_only", developer_mode: "unverified" } as const;

async function open(slot: Slot, unitId?: number, overrides: Partial<Printer> = {}) {
  const user = userEvent.setup();
  render(
    <PrinterCard
      printer={printer({
        id: "printer-1",
        slots: [slot],
        details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null, id: unitId }] },
        ...overrides,
      })}
    />,
  );
  await user.click(screen.getByRole("button", { name: /PLA/ }));
  return within(screen.getByRole("region", { name: `Filament in Slot ${slot.index} · AMS 1` }));
}

test("without Filament, a printer still reports its filament but cannot look up a spool", async () => {
  const api = fakeApi();
  await inComposition(
    { apps: [{ id: "printers", apiBase: "/api/printers/", sidebar: [], settingsSections: [], elements: [] }] },
    async () => {
      const shown = await open(orange, 0);
      await shown.findByRole("status", { name: "Filament not installed" });
      expect(shown.getByRole("heading", { name: "Orange" })).toBe(shown.getByRole("heading", { level: 4 }));
      expect(shown.queryByRole("link", { name: /spool/i })).toBeNull();
      expect(api.sent("GET", "/api/filament/printer-slot")).toEqual([]);
    },
  );
});

describe("the spool in a slot", () => {
  test("names one of your spools found by its RFID tag and opens it", async () => {
    const api = fakeApi({
      "GET /api/filament/spools/K7Q2M": stock("K7Q2M", 799.6, "Orange"),
      "GET /api/filament/printer-slot": {
        body: {
          spool: { code: "K7Q2M", color_name: "Orange", remaining_weight_grams: 799.6 },
          color: null,
          placed: null,
          place,
        },
      },
    });
    const shown = await open(orange, 0);
    expect((await shown.findByLabelText("Remaining weight")).getAttribute("value")).toBe("799.6");
    expect(shown.getByRole("link", { name: "Open spool →" }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
    expect(shown.queryAllByRole("button", { name: /Assign/ }).length).toBe(0);
    const [asked] = api.sent("GET", "/api/filament/printer-slot");
    expect(new URLSearchParams(asked?.query).get("tag")).toBe(TAG);
  });
});

describe("the spool in a monitoring-only slot", () => {
  test("monitoring keeps the link to a placed spool without offering to replace it", async () => {
    fakeApi({
      "GET /api/filament/spools/K7Q2M": stock("K7Q2M", 800, null),
      "GET /api/filament/printer-slot": {
        body: { spool: null, placed: { code: "K7Q2M", color_name: null, remaining_weight_grams: 800 }, place },
      },
    });
    const shown = await open({ ...orange, tag: undefined }, 0, monitoring);
    expect((await shown.findByLabelText("Remaining weight")).getAttribute("value")).toBe("800");
    expect(shown.getByRole("link", { name: "Open spool →" }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
    expect(shown.queryAllByRole("button", { name: /Assign/ }).length).toBe(0);
  });

  test("monitoring identifies an unknown RFID tag without offering to add the spool", async () => {
    fakeApi({ "GET /api/filament/printer-slot": { body: { spool: null, placed: null, place } } });
    const shown = await open(orange, 0, monitoring);
    expect(await shown.findByText(/No spool has this slot's RFID tag/)).toBeTruthy();
    expect(shown.queryAllByRole("link", { name: /Add.*spool/ }).length).toBe(0);
  });
});

describe("when no spool is matched to the slot", () => {
  test("offers to add a tagged spool none of your spools has, filled in from the slot", async () => {
    fakeApi({ "GET /api/filament/printer-slot": { body: { spool: null, color: null, place: null } } });
    const shown = await open(orange);
    expect(await shown.findByText("Not in your spools yet. No spool has this slot's RFID tag.")).toBeTruthy();
    const href = shown.getByRole("link", { name: "Add this spool →" }).getAttribute("href") ?? "";
    const [path, query] = href.split("?");
    expect(path).toBe("/filament/spools/new");
    expect(Object.fromEntries(new URLSearchParams(query))).toEqual({
      printer: "printer-1",
      slot: "3",
      unit: "AMS 1",
      tag_kind: "bambu_rfid",
      tag: TAG,
      brand: "Bambu Lab",
      product: "PLA Basic",
      material: "PLA",
      color: "#FF6A13",
      remaining: "80",
    });
  });

  test("says a slot without a tag can't be matched, without asking for spools", async () => {
    const api = fakeApi();
    const shown = await open({ ...orange, tag: undefined });
    expect(shown.getByText("No RFID tag, so this slot can't be matched to a spool yet.")).toBeTruthy();
    expect(api.sent("GET", "/api/filament/printer-slot")).toEqual([]);
  });

  test("names the slot's AMS and position once the filament service has that place", async () => {
    const api = fakeApi({
      "GET /api/filament/printer-slot": {
        body: {
          spool: null,
          placed: null,
          color: null,
          place,
        },
      },
    });
    const shown = await open({ ...orange, tag: undefined }, 0);
    expect(await shown.findByText("Position 3 · H2D Workshop A")).toBeTruthy();
    const [asked] = api.sent("GET", "/api/filament/printer-slot");
    expect(Object.fromEntries(new URLSearchParams(asked?.query))).toEqual({
      printer: "printer-1",
      unit_id: "0",
      slot: "3",
    });
    expect(shown.getByText("No RFID tag, so this slot can't be matched to a spool yet.")).toBeTruthy();
    expect(shown.getByRole("button", { name: "Assign a spool…" })).toBeTruthy();
    const add = shown.getByRole("link", { name: "Add a spool →" });
    expect(add.getAttribute("href")).toStartWith("/filament/spools/new?");
  });

  test("names an untagged external holder by its place, asking only by its holder", async () => {
    const api = fakeApi({
      "GET /api/filament/printer-slot": {
        body: { spool: null, color: null, place: { code: "left", name: "H2D Workshop External left", position: null } },
      },
    });
    const user = userEvent.setup();
    const external: Slot = {
      ...orange,
      tag: undefined,
      unit: undefined,
      external: true,
      index: 1,
      holder: "external:254",
    };
    render(<PrinterCard printer={printer({ id: "printer-1", slots: [external] })} />);
    await user.click(screen.getByRole("button", { name: /PLA/ }));
    const shown = within(screen.getByRole("region", { name: "Filament in External 1" }));

    expect(await shown.findByText("H2D Workshop External left")).toBeTruthy();
    const [asked] = api.sent("GET", "/api/filament/printer-slot");
    expect(Object.fromEntries(new URLSearchParams(asked?.query))).toEqual({
      printer: "printer-1",
      holder: "external:254",
    });
  });

  test("says so when your spools can't be read", async () => {
    fakeApi({ "GET /api/filament/printer-slot": { status: 502 } });
    const shown = await open(orange);
    await shown.findByRole("alert", { name: "Filament unavailable" });
    expect(shown.queryByRole("link", { name: /spool/ })).toBeNull();
  });
});
