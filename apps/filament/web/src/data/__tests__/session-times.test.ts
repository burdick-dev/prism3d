import { expect, test } from "bun:test";
import { nth } from "../../../../../../shared/web/__tests__/items";
import { changeBoundary, correction, whole } from "../session-times";

const started_at = "2026-01-01T00:00:00.123456-05:00";
const ended_at = "2026-01-01T05:00:00.123458Z";
const mid = "2026-01-01T05:00:00.123457Z";
const visit = { code: "K7Q2M", started_at, ended_at };
const session = { started_at, ended_at, spools: [visit] };

test("disjoint visits retain the same offset and their separate microsecond boundaries", () => {
  const split = {
    ...session,
    spools: [
      { ...visit, ended_at: mid },
      { ...visit, started_at: mid },
    ],
  };
  expect(correction(split)).toEqual(split);
  expect(correction({ ...split, spools: [visit, nth(split.spools, 1)] })).toBe("overlap");
  expect(correction({ ...session, spools: [{ ...visit, ended_at: null }] })).toBe("outside_session");
});

test("an equivalent instant in another time zone follows the session, but a part visit retains its actual times", () => {
  const same = { ...visit, started_at: "2026-01-01T05:00:00.123456Z", ended_at: "2026-01-01T06:00:00.123458+01:00" };
  const other = { ...visit, code: "M2FZC", started_at: mid };
  expect(whole(same, session)).toBe(true);
  expect(whole(other, session)).toBe(false);
  const draft = { ...session, spools: [same, other] };
  const changed = changeBoundary(draft, "started_at", "2026-01-01T01:00:00Z");
  expect(changed.spools).toEqual([{ ...same, started_at: changed.started_at }, other]);
  expect(changeBoundary(changed, "ended_at", mid).spools[1]).toEqual(other);
});

test("future, reversed, zero-length and empty sessions and visits outside the run cannot be saved", () => {
  for (const end of [null, started_at, "2025-12-31T00:00Z", "2999-01-01T00:00Z"]) {
    expect(correction({ ...session, ended_at: end })).toBe("finish");
  }
  expect(correction({ ...session, spools: [] })).toBe("no_spools");
  expect(correction({ ...session, started_at: mid })).toBe("outside_session");
  expect(correction({ ...session, ended_at: mid })).toBe("outside_session");
});
