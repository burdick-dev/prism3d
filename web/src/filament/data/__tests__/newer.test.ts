import { describe, expect, test } from "bun:test";
import { run } from "../../__tests__/drying-fixtures";
import { spool12 } from "../../__tests__/spool-fixtures";
import type { SpoolEvent } from "../spools";
import { newer } from "../use-spools";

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

  test("an equal answer, such as a corrected run, is shown", () => {
    const corrected = { ...spool12, drying: [run("sunlu", { hours: 8 })] };

    expect(newer({ ...spool12, drying: [run("sunlu")] }, corrected)).toBe(corrected);
  });
});
