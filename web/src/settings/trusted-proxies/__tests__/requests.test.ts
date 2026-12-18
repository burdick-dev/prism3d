import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { type Screen, unchanged, unconfirmed } from "../../address-list/requests";
import type { Proxies } from "../proxies";
import { trustTailscaleServe } from "../requests";

const path = "/api/filament/trusted-proxies";

/** A screen that records what it was told. */
function recorder() {
  const told: string[] = [];
  const screen: Screen<Proxies> = {
    show: (read) => told.push(`show ${read.proxies.length}`),
    hide: () => told.push("hide"),
    setError: (error) => told.push(`error ${error}`),
    setNotice: (notice) => told.push(`notice ${notice}`),
  };
  return { told, screen };
}

describe("trusting Tailscale serve", () => {
  test("is done once the server adds the addresses, and the list is read again", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { proxies: [], seen_from: null } } });
    api.route(`POST ${path}/tailscale-serve`, { status: 201, body: { proxies: [] } });
    const { told, screen } = recorder();
    expect(await trustTailscaleServe(screen)).toBe(true);
    expect(told).toEqual(["show 0", "error null"]);
  });

  test("gives the server's reason, or says nothing was changed", async () => {
    const api = fakeApi({ [`POST ${path}/tailscale-serve`]: { status: 409, body: { error: "::1 overlaps." } } });
    const refused = recorder();
    expect(await trustTailscaleServe(refused.screen)).toBe(false);
    expect(refused.told).toEqual(["notice ::1 overlaps."]);
    api.route(`POST ${path}/tailscale-serve`, { status: 503 });
    const failed = recorder();
    expect(await trustTailscaleServe(failed.screen)).toBe(false);
    expect(failed.told).toEqual([`notice ${unchanged}`]);
  });

  test("a lost answer says so and reads the list again", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: { proxies: [], seen_from: null } } });
    api.route(`POST ${path}/tailscale-serve`, () => Promise.reject(new TypeError("dropped")));
    const { told, screen } = recorder();
    expect(await trustTailscaleServe(screen)).toBe(false);
    expect(told).toEqual([`notice ${unconfirmed}`, "show 0", "error null"]);
  });
});
