import { afterEach, expect, jest, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  ams,
  blue,
  clean,
  externalPlace,
  fixture,
  holder,
  lookup,
  matched,
  member,
  openTile,
  panel,
  printer,
  sea,
  shownSpool,
} from "./fixture";

afterEach(clean);

const externalPanel = () => panel("Filament in External 1");
const unassigned = /No spool assigned/;

async function expectSpool(code: string) {
  await waitFor(async () => expect((await shownSpool())?.getAttribute("spool-code")).toBe(code));
}

// Unlike Testing Library's timer-backed finders, this does not advance the poll clock
// while waiting for a read already in flight to reach the DOM.
function whenVisible<T extends Element>(find: () => T | null) {
  const first = find();
  if (first) return Promise.resolve(first);
  return new Promise<T>((resolve) => {
    const observer = new MutationObserver(() => {
      const element = find();
      if (!element) return;
      observer.disconnect();
      resolve(element);
    });
    observer.observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true });
  });
}

test("a printer-reported holder is not called empty without installed inventory", async () => {
  const api = fixture({ installed: [] });
  api.mount(printer({ slots: [holder] }));
  await screen.findByRole("status", { name: "Filament not installed" });
  expect(screen.queryByText("Empty")).toBeNull();
  expect(screen.queryByRole("button", { name: /Assign/ })).toBeNull();
  expect(api.calls).toEqual([]);
});

test("a generic printer gains a holder only once Places confirms it, and loses it when removed", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(null, null) } });
  const card = api.mount(printer());
  await card.updateComplete;
  expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull();
  api.stream().emit("open");
  api.route(lookup, () => new Response(null, { status: 500 }));
  api.stream().emit("reset");
  expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull();
  api.route(lookup, () => matched(sea));
  api.stream().change("places");
  expect((await screen.findByRole("button", { name: /Sea.*PLA.*523 g.*SEA01/ })).tagName).toBe("BUTTON");
  expect(Object.fromEntries(api.sent(lookup)[0]?.url.searchParams ?? [])).toEqual({
    printer: "printer-1",
    holder: "external",
  });
  api.route(lookup, () => matched(null, null));
  api.stream().change("places");
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull());
});

test("one stream follows mounted holders and session-owned printer changes survive their removal", async () => {
  const api = fixture({
    routes: {
      [lookup]: () => matched(null),
      "GET /api/printers/": () => Response.json([printer({ slots: [holder] })]),
    },
  });
  const a = api.mount(printer());
  const b = api.mount(printer({ id: "core", slots: [holder] }));
  const observed = await screen.findAllByRole("button", { name: unassigned });
  expect(observed).toHaveLength(2);
  const fleet = api.mount(undefined, { id: "printer-1" });
  await waitFor(() => expect(screen.getAllByRole("button", { name: unassigned })).toHaveLength(3));
  const filament = api.stream();
  expect(api.streams.filter(({ url }) => url === "/api/filament/events")).toHaveLength(1);
  a.remove();
  b.remove();
  expect(filament.closed).toBe(false);
  const printers = api.streams.find(({ url }) => url === "/api/printers/events");
  if (!printers) throw new Error("Expected a printer change stream");
  printers.change("printer", printer({ slots: [{ ...holder, unreported: false, loaded: true, material: "PETG" }] }));
  await waitFor(() => expect(screen.getByRole("button", { name: /PETG/ }).getAttribute("aria-expanded")).toBe("false"));
  expect(filament.closed).toBe(true);
  expect(printers.closed).toBe(false);
  fleet.remove();
  expect(printers.closed).toBe(true);
});

test("unit reports and normal external sensors, even empty ones, never need a manual lookup", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(sea) } });
  const empty = { ...holder, unreported: false };
  api.mount(printer({ slots: [empty, { ...empty, index: 2, loaded: true, material: "ABS", remaining: 74 }] }));
  api.mount(printer({ id: "second", slots: [], details: ams }));
  expect((await screen.findByRole("button", { name: /ABS.*74%/ })).tagName).toBe("BUTTON");
  expect(screen.getByText("Empty").tagName).toBe("STRONG");
  expect(api.streams).toEqual([]);
  expect(api.sent(lookup)).toEqual([]);
});

test("a mixed report looks up only the manual holder, even if its spool lacks catalog details", async () => {
  const api = fixture({ routes: { [lookup]: () => matched({ ...sea, material: null, hex: null, color_name: null }) } });
  api.mount(
    printer({
      slots: [
        { ...holder, unreported: false },
        { ...holder, index: 2, holder: "external:2" },
      ],
    }),
  );
  expect((await screen.findByRole("button", { name: /Ext 2.*523 g.*SEA01/ })).tagName).toBe("BUTTON");
  expect(screen.getByText("Empty").tagName).toBe("STRONG");
  expect(api.sent(lookup).map(({ url }) => url.searchParams.get("holder"))).toEqual(["external:2"]);
});

test("an unassigned holder never claims a sensor reading; a linked cloud view only shows its inventory", async () => {
  const api = fixture({ session: member, routes: { [lookup]: () => matched(null) } });
  const node = api.mount(printer({ slots: [holder], status: "unavailable" }), { manualOnly: true });
  const button = await screen.findByRole("button", { name: unassigned });
  const external = within(screen.getByRole("region", { name: "External" }));
  expect(
    external.getByText("Assign a spool in Filament → Places. This printer does not report its filament.").tagName,
  ).toBe("P");
  expect(external.queryByText("Empty")).toBeNull();
  fireEvent.click(button);
  expect((await screen.findByText("No spool is assigned to it.")).tagName).toBe("P");
  expect(externalPanel().queryByRole("button", { name: /Assign/ })).toBeNull();
  node.printer = printer({ slots: [{ ...holder, unreported: false, loaded: true, material: "PLA" }] });
  await node.updateComplete;
  expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull();
});

test("reading and failure do not mean Empty; retry gives stock weight but no remaining percent", async () => {
  const pending = Promise.withResolvers<Response>();
  const api = fixture({ routes: { [lookup]: () => pending.promise } });
  api.mount(printer({ slots: [{ ...holder, remaining: 45 }] }));
  expect((await screen.findByText("Checking…")).tagName).toBe("STRONG");
  expect(screen.getByText("Reading your inventory.").tagName).toBe("P");
  expect(screen.queryByText("Empty")).toBeNull();
  pending.resolve(new Response(null, { status: 503 }));
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(screen.getByText("Spool unavailable").tagName).toBe("STRONG");
  expect(screen.queryByText("Empty")).toBeNull();
  api.route(lookup, () => matched(sea));
  fireEvent.click(retry);
  await openTile(/Ext 1.*Sea.*PLA.*523 g.*SEA01/);
  await waitFor(() => expect(externalPanel().getByText(sea.hex).tagName).toBe("DD"));
  expect(externalPanel().queryByText("Remaining")).toBeNull();
  const external = within(screen.getByRole("region", { name: "External" }));
  expect(external.getByText("From your inventory. This printer does not report its filament.").tagName).toBe("P");
});

test("a manual holder polls only while disconnected and stops on removal", async () => {
  jest.useFakeTimers();
  try {
    const api = fixture({ routes: { [lookup]: () => matched(null) } });
    const element = api.mount(printer({ slots: [holder] }));
    await whenVisible(() => screen.queryByRole("button", { name: unassigned }));
    api.stream().emit("open");
    await element.updateComplete;
    const connected = api.sent(lookup).length;
    api.route(lookup, () => matched(sea));
    api.stream().change("drying");
    jest.advanceTimersByTime(31_000);
    expect(api.sent(lookup)).toHaveLength(connected);
    expect(screen.queryByRole("button", { name: /SEA01/ })).toBeNull();
    api.stream().emit("error");
    jest.advanceTimersByTime(31_000);
    await whenVisible(() => screen.queryByRole("button", { name: /SEA01/ }));
    element.remove();
    const count = api.sent(lookup).length;
    expect(api.stream().closed).toBe(true);
    jest.advanceTimersByTime(31_000);
    expect(api.sent(lookup)).toHaveLength(count);
  } finally {
    jest.useRealTimers();
  }
});

test("an open manual holder reflects move, removal, reset, and reconnect using one lookup", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(sea) } });
  api.mount(printer({ slots: [holder] }));
  await openTile(/SEA01/);
  await expectSpool("SEA01");
  expect(api.sent(lookup)).toHaveLength(1);
  api.route(lookup, () => matched(blue));
  api.stream().change("spools", { ids: ["BLU01"] });
  await screen.findByRole("button", { name: /Blue.*PETG.*0 g.*BLU01/ });
  await expectSpool("BLU01");
  expect(externalPanel().getByText(blue.hex).tagName).toBe("DD");
  api.route(lookup, () => matched(null));
  api.stream().change("places");
  await screen.findByRole("button", { name: unassigned });
  expect(externalPanel().getByRole("heading").textContent).toBe("No spool assigned");
  expect(externalPanel().getByText("No spool is assigned to it.").tagName).toBe("P");
  api.route(lookup, () => matched(sea));
  api.stream().emit("reset");
  await expectSpool("SEA01");
  api.stream().emit("error");
  api.route(lookup, () => matched(blue));
  api.stream().emit("open");
  await expectSpool("BLU01");
  api.route(lookup, () => matched(null, null));
  api.stream().change("places");
  await screen.findByText("Spool unavailable");
  expect(screen.queryByRole("button", { name: /Assign|No spool assigned/ })).toBeNull();
});

test("an event supersedes the first lookup, and a failed refresh cannot claim the holder is unassigned", async () => {
  const pending = Promise.withResolvers<Response>();
  const api = fixture({ routes: { [lookup]: () => pending.promise } });
  api.mount(printer({ slots: [holder] }));
  await screen.findByText("Checking…");
  api.route(lookup, () => matched(null));
  api.stream().emit("open");
  await screen.findByRole("button", { name: unassigned });
  pending.resolve(matched(sea));
  api.route(lookup, () => new Response(null, { status: 502 }));
  api.stream().change("spools");
  await screen.findByRole("button", { name: "Try again" });
  expect(api.sent(lookup)[0]?.init.signal?.aborted).toBe(true);
  expect(screen.queryByText("Empty")).toBeNull();
  expect(screen.queryByRole("button", { name: /SEA01|No spool assigned/ })).toBeNull();
});

test("a failed refresh keeps the previous stock assignment with a freshness warning until retry", async () => {
  const api = fixture({ routes: { [lookup]: () => matched(sea) } });
  api.mount(printer({ slots: [holder] }));
  await openTile(/SEA01/);
  await expectSpool("SEA01");
  api.route(lookup, () => new Response(null, { status: 503 }));
  api.stream().change("places");
  await screen.findByText(/Spool may be out of date/);
  await expectSpool("SEA01");
  api.route(lookup, () => matched(blue));
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await expectSpool("BLU01");
  expect(screen.queryByText(/out of date/)).toBeNull();
});

test("polling neither supersedes an outstanding holder lookup nor freezes an open holder", async () => {
  jest.useFakeTimers();
  try {
    const pending = Promise.withResolvers<Response>();
    const api = fixture({ routes: { [lookup]: () => pending.promise } });
    api.mount(printer({ slots: [holder] }));
    await whenVisible(() => screen.queryByText("Checking…"));
    jest.advanceTimersByTime(31_000);
    expect(api.sent(lookup)).toHaveLength(1);
    api.route(lookup, () => matched(sea));
    pending.resolve(matched(sea));
    fireEvent.click(await whenVisible(() => screen.queryByRole("button", { name: /SEA01/ })));
    await whenVisible(() => document.querySelector('filament-spool[spool-code="SEA01"]'));
    api.route(lookup, () => matched({ ...sea, code: "SEA02" }, externalPlace));
    jest.advanceTimersByTime(31_000);
    await whenVisible(() => document.querySelector('filament-spool[spool-code="SEA02"]'));
  } finally {
    jest.useRealTimers();
  }
});
