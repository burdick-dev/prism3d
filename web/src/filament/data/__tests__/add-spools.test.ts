import { afterEach, describe, expect, test } from "bun:test";
import { fakeApi, resetFakeApi } from "../../../__tests__/fake-api";
import { addSpools } from "../add-spools";
import { SignedOut } from "../catalog";

const form = { color_id: "aqua", count: 1, starting_weight_grams: 1000, bought_as: "spool" as const };

afterEach(resetFakeApi);

describe("adding spools", () => {
  test("a request that never arrives asks to try again", async () => {
    fakeApi();
    globalThis.fetch = (async () => {
      throw new TypeError("offline");
    }) as unknown as typeof fetch;
    expect(await addSpools(form)).toEqual({ ok: false, error: "The spool could not be saved. Try again." });
  });

  test("an ended session goes to sign-in", async () => {
    const api = fakeApi({ "POST /api/filament/spools": { status: 401 } });
    await expect(addSpools(form)).rejects.toBeInstanceOf(SignedOut);
    expect(api.navigations()).toHaveLength(1);
  });

  test("a fault the service does not explain asks to try again", async () => {
    fakeApi({ "POST /api/filament/spools": { status: 500, body: { error: "database" } } });
    expect(await addSpools(form)).toEqual({ ok: false, error: "The spool could not be saved. Try again." });
  });
});
