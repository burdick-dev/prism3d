import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { type Address, unchanged, unconfirmed, unread } from "../addresses";
import { add, load, remove, type Screen } from "../requests";

const path = "/api/filament/spoolman/addresses";

/** A screen that records what it was told. */
function recorder() {
  const told: string[] = [];
  const screen: Screen = {
    show: (addresses: Address[]) => told.push(`show ${addresses.length}`),
    hide: () => told.push("hide"),
    setError: (error) => told.push(`error ${error}`),
    setNotice: (notice) => told.push(`notice ${notice}`),
  };
  return { told, screen };
}

const unreachable = () => Promise.reject(new TypeError("Failed to fetch"));

describe("Spoolman-compatible API address requests", () => {
  test("a list is shown, and one that cannot be reached or read says so", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { addresses: [] } } });
    const shown = recorder();
    await load(shown.screen);
    expect(shown.told).toEqual(["show 0", "error null"]);
    api.route(`GET ${path}`, unreachable);
    const lost = recorder();
    await load(lost.screen);
    expect(lost.told).toEqual([`error ${unread}`]);
    api.route(`GET ${path}`, { status: 200 });
    const garbled = recorder();
    await load(garbled.screen);
    expect(garbled.told).toEqual([`error ${unread}`]);
  });

  test("a filament service without the API hides the section", async () => {
    fakeApi({});
    const { told, screen } = recorder();
    await load(screen);
    expect(told).toEqual(["hide"]);
  });

  test("an add answers null once added, and the server's reason when refused", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { addresses: [] } } });
    api.route(`POST ${path}`, { status: 201, body: {} });
    const { told, screen } = recorder();
    expect(await add("192.168.1.42", "Voron", screen)).toBeNull();
    expect(told).toEqual(["show 0", "error null"]);
    api.route(`POST ${path}`, { status: 422, body: { error: "printer.local is not an address." } });
    expect(await add("printer.local", "Voron", screen)).toBe("printer.local is not an address.");
    api.route(`POST ${path}`, { status: 409, body: {} });
    expect(await add("192.168.1.42", "Voron", screen)).toBe(unchanged);
    api.route(`POST ${path}`, { status: 503 });
    expect(await add("192.168.1.42", "Voron", screen)).toBe(unchanged);
  });

  test("an add whose answer is lost says so and reads the list again", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { addresses: [] } } });
    api.route(`POST ${path}`, unreachable);
    const { told, screen } = recorder();
    expect(await add("192.168.1.42", "Voron", screen)).toBeNull();
    expect(told).toEqual([`notice ${unconfirmed}`, "show 0", "error null"]);
    expect(api.sent("POST", path)).toHaveLength(1);
  });

  test("an add or remove after the session ended goes to sign-in", async () => {
    const api = fakeApi({ [`POST ${path}`]: { status: 401 }, [`DELETE ${path}/a1`]: { status: 401 } });
    const { told, screen } = recorder();
    expect(await add("192.168.1.42", "Voron", screen)).toBe(unchanged);
    expect(await remove("a1", screen)).toBe(false);
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings", "/login?next=%2Fsettings"]);
    expect(told).toEqual([]);
  });

  test("a remove is done when the entry is gone, whoever removed it", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { addresses: [] } } });
    api.route(`DELETE ${path}/a1`, { status: 204 });
    const removed = recorder();
    expect(await remove("a1", removed.screen)).toBe(true);
    expect(removed.told).toEqual(["show 0", "error null"]);
    api.route(`DELETE ${path}/a1`, { status: 404 });
    const already = recorder();
    expect(await remove("a1", already.screen)).toBe(true);
    expect(already.told).toEqual(["show 0", "error null"]);
  });

  test("a remove that fails says nothing changed; one whose answer is lost reads the list again", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { addresses: [] } } });
    api.route(`DELETE ${path}/a1`, { status: 500 });
    const failed = recorder();
    expect(await remove("a1", failed.screen)).toBe(false);
    expect(failed.told).toEqual([`notice ${unchanged}`]);
    api.route(`DELETE ${path}/a1`, unreachable);
    const lost = recorder();
    expect(await remove("a1", lost.screen)).toBe(false);
    expect(lost.told).toEqual([`notice ${unconfirmed}`, "show 0", "error null"]);
  });
});
