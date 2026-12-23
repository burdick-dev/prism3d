import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  ams,
  clean,
  fixture,
  guest,
  holder,
  lookup,
  matched,
  openTile,
  panel,
  place,
  printer,
  sea,
  shownSpool,
  slot,
} from "./fixture";

afterEach(clean);

const TAG = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const orange = {
  ...slot,
  color: "#FF6A13",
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
};
const tagged = { ...orange, tag: { kind: "bambu_rfid", value: TAG } };
const monitoring = printer({ slots: [orange], details: ams, bambu_controls: "monitoring_only" });
monitoring.model = { ...monitoring.model, protocol: "bambu" };

test("without Filament, a printer still reports its filament without an inventory request", async () => {
  const api = fixture({ installed: [{ id: "printers", apiBase: "/api/printers/" }] });
  api.mount(printer({ slots: [tagged], details: ams }));
  await openTile();
  expect(await screen.findByRole("status", { name: "Filament not installed" })).toBeDefined();
  expect(panel().getByRole("heading", { name: "Orange" })).toBe(panel().getByRole("heading", { level: 4 }));
  expect(panel().queryByRole("link", { name: /spool/i })).toBeNull();
  expect(api.sent(lookup)).toEqual([]);
  expect(api.placed).toEqual([]);
});

test("a tag match places only the owner's published stock view, with code and material", async () => {
  const api = fixture({ routes: { [lookup]: () => Response.json({ spool: sea, placed: null, place }) } });
  api.mount(printer({ slots: [tagged], details: ams }));
  await openTile();
  await waitFor(() => {
    expect(api.placed.map(({ owner, tag }) => [owner, tag])).toEqual([["filament", "filament-spool"]]);
    expect(
      screen.getByRole("region", { name: "Filament in Slot 3 · AMS 1" }).querySelectorAll("filament-spool"),
    ).toHaveLength(1);
  });
  const view = await shownSpool();
  expect(view?.getAttribute("spool-code")).toBe("SEA01");
  expect(view?.getAttribute("material-label")).toBe("PLA");
  expect(panel().queryByRole("button", { name: /Assign/ })).toBeNull();
  expect(api.sent(lookup)[0]?.url.searchParams.get("tag")).toBe(TAG);
});

test("a recovered inventory revision refreshes an open sensor slot without reading the fleet", async () => {
  const fleet = "GET /api/printers/";
  const api = fixture({
    routes: {
      [fleet]: () => Response.json([printer({ slots: [tagged], details: ams })]),
      [lookup]: () => Response.json({ spool: sea, placed: null, place }),
    },
  });
  api.mount(undefined, { id: "printer-1" });
  await openTile();
  await waitFor(async () => expect((await shownSpool())?.getAttribute("spool-code")).toBe("SEA01"));
  const printerReads = api.sent(fleet).length;
  api.route(lookup, () => Response.json({ spool: { ...sea, code: "NEW01" }, placed: null, place }));
  api.stream().change("printer-slots");
  await waitFor(async () => expect((await shownSpool())?.getAttribute("spool-code")).toBe("NEW01"));
  expect(api.sent(fleet)).toHaveLength(printerReads);
});

test("an installed publication that fails to load is unavailable, not absent or empty", async () => {
  const api = fixture({
    routes: { [lookup]: () => matched(sea, place) },
    async placeElement() {
      throw new Error("Unavailable module");
    },
  });
  api.mount(printer({ slots: [orange], details: ams }));
  await openTile();
  const details = panel();
  await details.findByRole("alert", { name: "Filament unavailable" });
  expect(details.queryByRole("status", { name: "Filament not installed" })).toBeNull();
  expect(details.queryByRole("link", { name: "Add a spool →" })).toBeNull();
  expect(details.queryByRole("link", { name: "Open spool →" })).toBeNull();
  expect(details.queryByLabelText("Remaining weight")).toBeNull();
});

test("a monitoring-only printer can show the matched spool but not replace it", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(sea, place) } });
  const element = api.mount(monitoring, { canEdit: true });
  await openTile();
  await waitFor(async () => expect((await shownSpool())?.getAttribute("spool-code")).toBe("SEA01"));
  expect(panel().queryByRole("button", { name: /Assign/ })).toBeNull();
  const events: unknown[] = [];
  document.body.addEventListener(
    "printers-readings-edit",
    (event) => {
      if (event instanceof CustomEvent) events.push(event.detail);
    },
    { once: true },
  );
  fireEvent.click(panel().getByRole("button", { name: "Open Edit printer" }));
  expect(events).toEqual([{ printerId: "printer-1" }]);
  expect(element.shadowRoot).toBeNull();
});

test("a monitoring-only printer identifies an unknown tag without offering to add a spool", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(null, place) } });
  api.mount({ ...monitoring, slots: [tagged] });
  await openTile();
  expect((await panel().findByText(/No spool has this slot's RFID tag/)).tagName).toBe("P");
  expect(panel().queryByRole("link", { name: /Add.*spool/ })).toBeNull();
});

test("a guest can inspect an unmatched slot without editing, including after a session becomes read-only", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(null, place) } });
  const element = api.mount(printer({ slots: [orange], details: ams }));
  await openTile();
  fireEvent.click(await screen.findByRole("button", { name: "Assign a spool…" }));
  await screen.findByRole("dialog");
  api.runtime.setSession({ ...guest, epoch: 2 });
  await element.updateComplete;
  expect(screen.queryByRole("dialog")).toBeNull();
  await openTile();
  expect((await screen.findByText(/No RFID tag, so this slot can't be matched/)).tagName).toBe("P");
  expect(panel().queryByRole("button", { name: /Assign/ })).toBeNull();
  expect(panel().queryByRole("link", { name: /Add/ })).toBeNull();
});

test("the link to add a previously unknown tagged spool carries the reported slot's details", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(null, null) } });
  const unitWithoutId = { ...ams, units: [{ name: "AMS 1", humidity: null, temperature: null }] };
  api.mount(printer({ slots: [tagged], details: unitWithoutId }));
  await openTile();
  const add = await screen.findByRole("link", { name: "Add this spool →" });
  expect(panel().getByText(/No spool has this slot's RFID tag/).tagName).toBe("P");
  const url = new URL(add.getAttribute("href") ?? "/", "http://localhost");
  expect(url.pathname).toBe("/filament/spools/new");
  expect(Object.fromEntries(url.searchParams)).toEqual({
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

test("loose untagged filament remains inspectable without asking for a spool", async () => {
  const api = fixture();
  api.mount(printer({ slots: [{ ...orange, unit: undefined }] }));
  await openTile();
  const view = within(await screen.findByRole("region", { name: "Filament in Slot 3" }));
  expect((await view.findByText(/No RFID tag/)).tagName).toBe("P");
  expect(view.queryByRole("button", { name: /Assign/ })).toBeNull();
  expect(api.sent(lookup)).toEqual([]);
});

test("the service names the slot's AMS position, including unit ID zero", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(null, place) } });
  api.mount(printer({ slots: [slot], details: ams }));
  await openTile();
  expect((await screen.findByText("Position 3 · H2D Workshop A")).tagName).toBe("P");
  expect(Object.fromEntries(api.sent(lookup)[0]?.url.searchParams ?? [])).toEqual({
    printer: "printer-1",
    unit_id: "0",
    slot: "3",
  });
  expect(panel().getByRole("button", { name: "Assign a spool…" }).tagName).toBe("BUTTON");
  expect(panel().getByRole("link", { name: "Add a spool →" }).getAttribute("href")).toStartWith(
    "/filament/spools/new?",
  );
});

test("an external sensor reads its place by holder instead of unit or position", async () => {
  const api = fixture({
    routes: { [lookup]: () => matched(null, { code: "left", name: "External left", position: null }) },
  });
  api.mount(printer({ slots: [{ ...orange, unit: undefined, external: true, index: 1, holder: "external:254" }] }));
  await openTile();
  expect((await screen.findByText("External left")).tagName).toBe("P");
  expect(Object.fromEntries(api.sent(lookup)[0]?.url.searchParams ?? [])).toEqual({
    printer: "printer-1",
    holder: "external:254",
  });
});

test("a failed or malformed inventory lookup does not say no spool matched and can be retried", async () => {
  const api = fixture({ routes: { [lookup]: () => new Response(null, { status: 502 }) } });
  api.mount(printer({ slots: [tagged], details: ams }));
  await openTile();
  await screen.findByRole("alert", { name: "Filament unavailable" });
  expect(panel().queryByRole("link", { name: /spool/ })).toBeNull();
  api.route(lookup, () => Response.json({ place: {}, spool: null }));
  fireEvent.click(panel().getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(api.sent(lookup)).toHaveLength(2));
  await panel().findByRole("alert", { name: "Filament unavailable" });
  api.route(lookup, () => matched(null, null));
  fireEvent.click(panel().getByRole("button", { name: "Try again" }));
  expect((await screen.findByRole("link", { name: "Add this spool →" })).getAttribute("href")).toStartWith(
    "/filament/",
  );
});

test("a late lookup cannot replace the details after the printer ID changes", async () => {
  const slow = Promise.withResolvers<Response>();
  const api = fixture({
    routes: {
      "GET /api/printers/": () =>
        Response.json([
          printer({ slots: [tagged], details: ams }),
          printer({ id: "printer-2", slots: [{ ...orange, material: "PETG" }], details: ams }),
        ]),
      [lookup]: () => slow.promise,
    },
  });
  const element = api.mount(undefined, { id: "printer-1" });
  await openTile();
  await screen.findByRole("status");
  element.setAttribute("printer-id", "printer-2");
  api.route(lookup, () => matched(null, place));
  await openTile(/PETG/);
  slow.resolve(Response.json({ spool: sea, placed: null, place }));
  expect((await screen.findByRole("button", { name: "Assign a spool…" })).tagName).toBe("BUTTON");
  expect(api.sent(lookup)[0]?.init.signal?.aborted).toBe(true);
  expect(api.sent(lookup).map(({ url }) => url.searchParams.get("printer"))).toEqual(["printer-1", "printer-2"]);
  expect(api.placed).toEqual([]);
});

test("closing a sensor slot aborts its lookup but does not stop the still-visible manual holder", async () => {
  const slow = Promise.withResolvers<Response>();
  const api = fixture({ routes: { [lookup]: () => matched(null) } });
  api.mount(printer({ slots: [tagged, holder], details: ams }));
  await screen.findByRole("button", { name: /No spool assigned/ });
  api.route(lookup, () => slow.promise);
  const tile = await openTile();
  await screen.findByRole("status");
  const sensor = api.sent(lookup).find(({ url }) => url.searchParams.has("tag"));
  expect(sensor?.init.signal?.aborted).toBe(false);
  fireEvent.keyDown(tile, { key: "Escape" });
  await waitFor(() => expect(sensor?.init.signal?.aborted).toBe(true));
  expect(api.stream().closed).toBe(false);
  api.route(lookup, () => matched(sea));
  api.stream().change("places");
  expect(await screen.findByRole("button", { name: /SEA01/ })).toHaveProperty("tagName", "BUTTON");
});
