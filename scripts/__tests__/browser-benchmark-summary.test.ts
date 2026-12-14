import { expect, test } from "bun:test";
import { evidenceOf } from "../../e2e/benchmarks/summary";

test("browser benchmark evidence summarizes samples in milliseconds without attributing them to a function", () => {
  const samples = [25, 10, 35, 10];
  const evidence = evidenceOf("My Spools search", samples);
  expect(evidence).toEqual({
    format: "repowise-evidence-v1",
    kind: "benchmark",
    tool: { name: "playwright" },
    benchmarks: [
      {
        name: "My Spools search",
        unit: "ms",
        lower_is_better: true,
        rounds: 4,
        iterations: 1,
        min: 10,
        max: 35,
        mean: 20,
        median: 17.5,
        stddev: Math.sqrt(112.5),
      },
    ],
  });
  expect(samples).toEqual([25, 10, 35, 10]);
});

test.each([[], [0], [-1], [Number.NaN], [Number.POSITIVE_INFINITY]])("rejects invalid samples %j", (...samples) => {
  expect(() => evidenceOf("My Spools search", samples)).toThrow("positive, finite samples");
});
