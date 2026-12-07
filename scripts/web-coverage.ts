// Completes the web app's LCOV report. `bun test --coverage` reports only the files a test
// imports, so a screen with no test would not count against coverage at all. This rewrites the
// report's paths from the web directory to the repository root, and adds every untested source
// file with each code line at zero hits.
//
//   bun scripts/web-coverage.ts web/coverage/lcov.info
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";

const report = process.argv[2] ?? "web/coverage/lcov.info";
const webRoot = "web";
const sourceRoot = join(webRoot, "src");

function sourceFiles(directory: string): string[] {
  return readdirSync(directory).flatMap((name) => {
    const path = join(directory, name);
    if (statSync(path).isDirectory()) return sourceFiles(path);
    const isSource = /\.(ts|tsx)$/.test(name);
    // main.tsx only mounts the app; the Playwright scenarios run it.
    const isTestSupport =
      /\.test\.(ts|tsx)$/.test(name) ||
      name === "main.tsx" ||
      path.includes("/src/test/") ||
      path.includes("/__tests__/");
    return isSource && !isTestSupport ? [path] : [];
  });
}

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

const measured = readFileSync(report, "utf8").replace(
  /^SF:(?!web\/)(.*)$/gm,
  (_, path: string) => `SF:${join(webRoot, path)}`,
);
const covered = new Set([...measured.matchAll(/^SF:(.*)$/gm)].map((match) => match[1]));
const missing = sourceFiles(sourceRoot).filter((path) => !covered.has(path));

writeFileSync(report, [measured.trimEnd(), ...missing.map(untested)].join("\n") + "\n");
for (const path of missing) console.log(`no test imports ${relative(".", path)}; counted at 0%`);
