import { describe, expect, test } from "bun:test";
import { run, spool as spool12 } from "../../drying/__tests__/fixture";
import { newer } from "../spool-order";
import type { SpoolEvent } from "../spools";

const weighed: SpoolEvent = { kind: "weighed", detail: { from: 640, to: 600 }, at: "2026-12-11T10:00:00Z" };

describe("the newer of two answers for one spool", () => {
  test("a longer history wins, whatever its drying runs", () => {
    const later = { ...spool12, history: [...spool12.history, weighed] };
    const dried = { ...spool12, drying: [run("sunlu")] };

    expect(newer(dried, later)).toBe(later);
    expect(newer(later, dried)).toBe(later);
  });

  test("with the same history, an answer with fewer drying runs was overtaken", () => {
    const dried = { ...spool12, drying: [run("sunlu")] };

    expect(newer(dried, spool12)).toBe(dried);
    expect(newer(spool12, dried)).toBe(dried);
  });

  test("a corrected run is shown, and a slow answer read before the correction is not", () => {
    const before = { ...spool12, drying: [run("sunlu")] };
    const corrected = { ...spool12, drying: [run("sunlu", { hours: 8, updated_at: "2026-12-18T10:00:00Z" })] };

    expect(newer(before, corrected)).toBe(corrected);
    // A weighing sent before the correction answers after it, with the run at 6 h.
    expect(newer(corrected, before)).toBe(corrected);
  });

  test("with nothing to tell them apart, the answer is shown", () => {
    const again = { ...spool12, drying: [run("sunlu")] };

    expect(newer({ ...spool12, drying: [run("sunlu")] }, again)).toBe(again);
  });

  test("a correction can shorten or remove automatic history without losing manual edits", () => {
    const auto = run("visit", { automatic_session_id: "session", updated_at: "2026-12-12T08:00:00Z" });
    const manual = run("typed");
    const before = { ...spool12, drying: [auto, manual] };
    const after = { ...spool12, drying: [manual] };
    expect(newer(before, after)).toBe(after);
    expect(newer(after, before)).toBe(before);
    expect(newer(after, { ...spool12, drying: [auto] })).toBe(after);
    const older = new Date(Date.parse(manual.updated_at) - 1000).toISOString();
    expect(newer(before, { ...spool12, drying: [auto, { ...manual, updated_at: older }] })).toBe(before);
  });
});
