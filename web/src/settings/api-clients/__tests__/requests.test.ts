import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { type Client, lostRegistration, type Registered, unchanged, unconfirmed, unread, unshown } from "../clients";
import { load, register, revoke, type Screen } from "../requests";

const path = "/api/filament/clients";

/** A screen that records what it was told. */
function recorder() {
  const told: string[] = [];
  const screen: Screen = {
    show: (clients: Client[]) => told.push(`show ${clients.length}`),
    close: () => told.push("close"),
    hide: () => told.push("hide"),
    setError: (error) => told.push(`error ${error}`),
    setNotice: (notice) => told.push(`notice ${notice}`),
    setRegistered: (made: Registered) => told.push(`registered ${made.secret}`),
  };
  return { told, screen };
}

const unreachable = () => Promise.reject(new TypeError("Failed to fetch"));

describe("API client requests", () => {
  test("a list that cannot be reached, or that is not a list, says it could not be read", async () => {
    const api = fakeApi({ [`GET ${path}`]: unreachable });
    const lost = recorder();
    await load(lost.screen);
    expect(lost.told).toEqual([`error ${unread}`]);
    api.route(`GET ${path}`, { status: 200 });
    const empty = recorder();
    await load(empty.screen);
    expect(empty.told).toEqual([`error ${unread}`]);
  });

  test("a register whose answer is lost says the secret may be lost, reads the list again and is not sent again", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { clients: [] } } });
    api.route(`POST ${path}`, unreachable);
    const { told, screen } = recorder();
    expect(await register("Scale", ["condition:write"], screen)).toBe(true);
    expect(told).toEqual([`notice ${lostRegistration}`, "show 0", "error null"]);
  });

  test("a revoke refused because sign-in went off closes the section and the dialog", async () => {
    fakeApi({ [`DELETE ${path}/c1`]: { status: 403 } });
    const { told, screen } = recorder();
    expect(await revoke("c1", screen)).toBe(true);
    expect(told).toEqual(["close"]);
  });

  test("a register refused because sign-in went off closes the section", async () => {
    fakeApi({ [`POST ${path}`]: { status: 403 } });
    const { told, screen } = recorder();
    expect(await register("Scale", ["condition:write"], screen)).toBe(false);
    expect(told).toEqual(["close"]);
  });

  test("a register that fails, or whose secret cannot be read, says so", async () => {
    const api = fakeApi({ [`POST ${path}`]: { status: 500 }, [`GET ${path}`]: { body: { clients: [] } } });
    const first = recorder();
    expect(await register("Scale", ["condition:write"], first.screen)).toBe(false);
    expect(first.told).toEqual([`notice ${unchanged}`]);
    api.route(`POST ${path}`, { status: 422 });
    const unexplained = recorder();
    expect(await register("Scale", ["condition:write"], unexplained.screen)).toBe(false);
    expect(unexplained.told).toEqual([`notice ${unchanged}`]);
    api.route(`POST ${path}`, { status: 201 });
    const second = recorder();
    expect(await register("Scale", ["condition:write"], second.screen)).toBe(true);
    expect(second.told[0]).toBe(`notice ${unshown}`);
  });

  test("a register while signed out goes to sign in", async () => {
    const api = fakeApi({ [`POST ${path}`]: { status: 401 } });
    expect(await register("Scale", ["condition:write"], recorder().screen)).toBe(false);
    expect(api.navigations()).toHaveLength(1);
  });

  test("a revoke already done elsewhere counts as done; a lost answer says so", async () => {
    const api = fakeApi({ [`DELETE ${path}/c1`]: { status: 404 }, [`GET ${path}`]: { body: { clients: [] } } });
    const gone = recorder();
    expect(await revoke("c1", gone.screen)).toBe(true);
    expect(gone.told).toEqual(["show 0", "error null"]);
    api.route(`DELETE ${path}/c1`, unreachable);
    const lost = recorder();
    expect(await revoke("c1", lost.screen)).toBe(false);
    expect(lost.told).toEqual([`notice ${unconfirmed}`, "show 0", "error null"]);
    api.route(`DELETE ${path}/c1`, { status: 401 });
    expect(await revoke("c1", recorder().screen)).toBe(false);
    expect(api.navigations()).toHaveLength(1);
  });
});
