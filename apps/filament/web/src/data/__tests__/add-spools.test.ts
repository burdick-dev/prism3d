import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { runtimeFor } from "@prism3d/shared/runtime";
import { resetFakeApi } from "../../../../../../shared/web/__tests__/fake-api";
import { fakeApi, member } from "../../__tests__/fixture";
import { addSpools } from "../add-spools";
import { SignedOut } from "../request";

const form = { color_id: "aqua", count: 1, starting_weight_grams: 1000, bought_as: "spool" as const };

afterEach(resetFakeApi);
beforeEach(() => runtimeFor(document).setSession({ epoch: 1, access: member }));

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

  test("a slot add without proof is not sent as an ordinary add", async () => {
    const api = fakeApi({ "POST /api/filament/spools": { status: 201 } });
    const result = await addSpools({ ...form, place: "AM6", position: 3 }, null);
    expect(result.ok).toBe(false);
    expect(api.sent("POST", "/api/filament/spools")).toEqual([]);
  });
});
