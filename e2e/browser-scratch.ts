import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// The Playwright web servers run in dedicated processes. Register cleanup before
// starting a build and keep it synchronous so it also runs on startup failure.
export function browserScratch(prefix: string): string {
  const directory = mkdtempSync(join(tmpdir(), prefix));
  process.once("exit", () => rmSync(directory, { recursive: true, force: true }));
  process.once("SIGINT", () => process.exit(130));
  process.once("SIGTERM", () => process.exit(143));
  return directory;
}
