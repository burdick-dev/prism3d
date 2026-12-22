// Completes the web app's LCOV report. `bun test --coverage` reports only the files a test
// imports, so a screen with no test would not count against coverage at all. This rewrites the
// report's paths from the web directory to the repository root, and adds every untested source
// file with each code line at zero hits.
//
//   bun scripts/web-coverage.ts web/coverage/lcov.info coverage/lcov.info
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { webSource, webSourceRoots } from "./file-coverage";

const report = process.argv[2] ?? "web/coverage/lcov.info";
const elementsReport = process.argv[3];

/** Lines that hold code: not blank, not only a comment, not only an import or closing brace. */
function codeLines(path: string): number[] {
  return readFileSync(path, "utf8")
    .split("\n")
    .flatMap((line, index) => {
      const text = line.trim();
      const skip =
        text === "" ||
        text.startsWith("//") ||
        text.startsWith("*") ||
        text.startsWith("/*") ||
        /^[}\])];?,?$/.test(text);
      return skip ? [] : [index + 1];
    });
}

function untested(path: string): string {
  const lines = codeLines(path);
  return [`SF:${path}`, ...lines.map((line) => `DA:${line},0`), `LF:${lines.length}`, "LH:0", "end_of_record"].join(
    "\n",
  );
}

const legacy = readFileSync(report, "utf8").replace(
  /^SF:src\/(.*)$/gm,
  (_, path: string) => `SF:${join("web/src", path)}`,
);
const measured = elementsReport ? `${legacy.trimEnd()}\n${readFileSync(elementsReport, "utf8")}` : legacy;
const covered = new Set([...measured.matchAll(/^SF:(.*)$/gm)].map((match) => match[1]));
const missing = webSourceRoots.flatMap((root) =>
  [...new Bun.Glob(`${root}/**/*.{ts,tsx}`).scanSync()].filter((path) => webSource(path) && !covered.has(path)),
);

writeFileSync(report, `${[measured.trimEnd(), ...missing.map(untested)].join("\n")}\n`);
for (const path of missing) console.log(`no test imports ${path}; counted at 0%`);
