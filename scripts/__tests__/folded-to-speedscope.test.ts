import { expect, test } from "bun:test";
import { resolve } from "node:path";

const converter = resolve(import.meta.dir, "../folded-to-speedscope.py");

function convert(input: string) {
  return Bun.spawnSync(["python3", converter], { stdin: Buffer.from(input) });
}

test("Speedscope keeps the same frames, root-to-leaf stacks, and sample counts", () => {
  const result = convert(
    "[unknown];filament::check (/path with spaces/crates/filament/src/lib.rs:10) 3\n\n" +
      "[unknown];filament::check (/path with spaces/crates/filament/src/lib.rs:10);sqlite3_open 7\n",
  );
  expect(result.exitCode).toBe(0);
  expect(JSON.parse(result.stdout.toString())).toEqual({
    $schema: "https://www.speedscope.app/file-format-schema.json",
    shared: {
      frames: [
        { name: "[unknown]" },
        { name: "filament::check", file: "/path with spaces/crates/filament/src/lib.rs", line: 10 },
        { name: "sqlite3_open" },
      ],
    },
    profiles: [
      {
        type: "sampled",
        name: "filament-service check-catalog",
        unit: "none",
        startValue: 0,
        endValue: 10,
        samples: [[0, 1], [0, 1, 2]],
        weights: [3, 7],
      },
    ],
  });
});

test.each(["", "frame;leaf not-a-count\n", "frame;leaf 0\n"])("rejects an empty or invalid profile %j", (input) => {
  const result = convert(input);
  expect(result.exitCode).toBe(1);
  expect(result.stdout.toString()).toBe("");
});
