import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { unchanged, unconfirmed } from "../../address-list/requests";
import { type Connection, unread } from "../connection";
import { forget, load, type Screen, save } from "../requests";

const path = "/api/filament/tailscale";
const connection: Connection = {
  kind: "access_token",
  saved_at: "2026-12-18T09:00:00Z",
  tailnet: "example-tailnet.ts.net",
  read_at: "2026-12-18T09:58:00Z",
  read_failure: null,
  devices: 2,
};

/** A screen that records what it was told. */
function recorder() {
  const told: string[] = [];
  const screen: Screen = {
    show: (shown) => told.push(shown ? `show ${shown.devices}` : "show none"),
    hide: () => told.push("hide"),
    setError: (error) => told.push(`error ${error}`),
    setNotice: (notice) => told.push(`notice ${notice}`),
  };
  return { told, screen };
}

describe("Tailscale requests", () => {
  test("load shows the token's state, hides without the settings, and says when it can't be read", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { connection } } });
    const shown = recorder();
    await load(shown.screen);
    expect(shown.told).toEqual(["show 2", "error null"]);
    api.route(`GET ${path}`, { body: { connection: null } });
    const none = recorder();
    await load(none.screen);
    expect(none.told).toEqual(["show none", "error null"]);
    api.route(`GET ${path}`, { body: {} });
    const garbled = recorder();
    await load(garbled.screen);
    expect(garbled.told).toEqual([`error ${unread}`]);
    api.route(`GET ${path}`, { status: 404 });
    const missing = recorder();
    await load(missing.screen);
    expect(missing.told).toEqual(["hide"]);
  });

  test("save answers null once saved, Tailscale's refusal, or that nothing changed", async () => {
    const api = fakeApi({ [`PUT ${path}`]: { body: { connection } } });
    const saved = recorder();
    expect(await save("tskey-api-abc", "", saved.screen)).toBeNull();
    expect(saved.told).toEqual(["show 2"]);
    expect(nth(api.sent("PUT", path), 0).body).toEqual({ secret: "tskey-api-abc", client_id: null });
    api.route(`PUT ${path}`, { status: 422, body: { error: "Tailscale refused the credential." } });
    expect(await save("tskey-api-bad", "", recorder().screen)).toBe("Tailscale refused the credential.");
    api.route(`PUT ${path}`, { status: 422 });
    expect(await save("tskey-api-bad", "", recorder().screen)).toBe(unchanged);
    api.route(`PUT ${path}`, { status: 200, body: {} });
    expect(await save("tskey-api-abc", "", recorder().screen)).toBe(unchanged);
  });

  test("a save whose answer is lost says so and reads again", async () => {
    fakeApi({
      [`PUT ${path}`]: () => Promise.reject(new TypeError("dropped")),
      [`GET ${path}`]: { body: { connection } },
    });
    const { told, screen } = recorder();
    expect(await save("tskey-api-abc", "k1", screen)).toBeNull();
    expect(told).toEqual([`notice ${unconfirmed}`, "show 2", "error null"]);
  });

  test("forget shows no token once forgotten, and says so when it was not", async () => {
    const api = fakeApi({ [`DELETE ${path}`]: { status: 204 } });
    const forgotten = recorder();
    await forget(forgotten.screen);
    expect(forgotten.told).toEqual(["show none"]);
    api.route(`DELETE ${path}`, { status: 500 });
    const failed = recorder();
    await forget(failed.screen);
    expect(failed.told).toEqual([`notice ${unchanged}`]);
    api.route(`DELETE ${path}`, () => Promise.reject(new TypeError("dropped")));
    api.route(`GET ${path}`, { body: { connection } });
    const lost = recorder();
    await forget(lost.screen);
    expect(lost.told).toEqual([`notice ${unconfirmed}`, "show 2", "error null"]);
  });

  test("a session that ended sends saving and forgetting to sign in", async () => {
    const api = fakeApi({ [`PUT ${path}`]: { status: 401 }, [`DELETE ${path}`]: { status: 401 } });
    expect(await save("tskey-api-abc", "", recorder().screen)).toBe(unchanged);
    await forget(recorder().screen);
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings", "/login?next=%2Fsettings"]);
  });
});
