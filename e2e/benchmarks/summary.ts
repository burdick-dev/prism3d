import { required } from "../required";

/** A browser interaction is a benchmark series, not a measurement of any one function. */
export function evidenceOf(name: string, samples: number[]) {
  if (!samples.length || samples.some((sample) => !Number.isFinite(sample) || sample <= 0)) {
    throw new Error("A browser benchmark needs positive, finite samples");
  }
  const sorted = [...samples].sort((a, b) => a - b);
  const rounds = sorted.length;
  const mean = sorted.reduce((sum, sample) => sum + sample, 0) / rounds;
  const at = (index: number) => required(sorted[index], `sample ${index + 1} of ${rounds}`);
  const median = (at(Math.floor((rounds - 1) / 2)) + at(Math.floor(rounds / 2))) / 2;
  const variance = sorted.reduce((sum, sample) => sum + (sample - mean) ** 2, 0) / rounds;
  return {
    format: "repowise-evidence-v1",
    kind: "benchmark",
    tool: { name: "playwright" },
    benchmarks: [
      {
        name,
        unit: "ms",
        lower_is_better: true,
        rounds,
        iterations: 1,
        min: sorted[0],
        max: sorted[rounds - 1],
        mean,
        median,
        stddev: Math.sqrt(variance),
      },
    ],
  };
}
