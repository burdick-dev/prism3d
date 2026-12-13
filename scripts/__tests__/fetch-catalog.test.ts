import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

/**
 * docker/fetch-catalog.sh against a fake `oras` that serves a registry from a folder and logs every
 * reference it is asked for, so each test sees which manifest the script chose and what it wrote.
 */
const script = resolve(import.meta.dir, "../../docker/fetch-catalog.sh");
const artifactType = "application/vnd.burdick-dev.filament-catalog.v4";

const sha256 = (data: string) => createHash("sha256").update(data).digest("hex");

let root: string;
let registry: string;
let log: string;
let bin: string;
/** Each published version's manifest digest, as a registry gives it. */
const digests: Record<string, string> = {};

/** A file name a reference can be stored under. */
const key = (reference: string) => reference.replaceAll("/", "%2F");

function publish(repository: string, version: string, type = artifactType) {
  const sqlite = `catalog ${version}`;
  const manifest = JSON.stringify({
    version,
    license: "MIT",
    attribution: "Credit.",
    sources: [],
    files: { "catalog.sqlite.gz": sha256(sqlite) },
  });
  const layers = [
    ["manifest.json", manifest],
    ["catalog.sqlite.gz", sqlite],
  ].map(([title, data]) => {
    const digest = `sha256:${sha256(data)}`;
    writeFileSync(join(registry, "blobs", key(`${repository}@${digest}`)), data);
    return { digest, annotations: { "org.opencontainers.image.title": title } };
  });
  const oci = JSON.stringify({ artifactType: type, layers });
  const digest = `sha256:${sha256(oci)}`;
  digests[version] = digest;
  for (const reference of [`${repository}:${version}`, `${repository}@${digest}`]) {
    writeFileSync(join(registry, "manifests", key(reference)), oci);
  }
}

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "fetch-catalog-"));
  registry = join(root, "registry");
  log = join(root, "oras.log");
  bin = join(root, "bin");
  for (const folder of [join(registry, "manifests"), join(registry, "blobs"), bin]) {
    mkdirSync(folder, { recursive: true });
  }
  // oras manifest fetch --output <file> <reference> | oras blob fetch --output <file> <repo@digest>
  writeFileSync(
    join(bin, "oras"),
    `#!/bin/sh
set -eu
kind=$1 out=$4 reference=$5
echo "$kind $reference" >> "${log}"
file=$(printf '%s' "$reference" | sed 's|/|%2F|g')
case $kind in
  manifest) cp "${registry}/manifests/$file" "$out" ;;
  blob) cp "${registry}/blobs/$file" "$out" ;;
esac
`,
  );
  chmodSync(join(bin, "oras"), 0o755);
  publish("ghcr.io/burdick-dev/filament-catalog", "2026.12.12.2");
  publish("ghcr.io/burdick-dev/filament-catalog", "2026.12.12.3");
  publish("localhost:5000/filament-catalog", "2026.12.12.2");
  publish("ghcr.io/burdick-dev/filament-catalog", "3", "application/vnd.burdick-dev.filament-catalog.v3");
});

afterEach(() => rmSync(root, { recursive: true, force: true }));

/** Runs the script with the pin file holding `from`, and the override if one is given. */
function fetchCatalog(from: string, override?: string) {
  const pin = join(root, "filament-catalog.Dockerfile");
  writeFileSync(pin, `# The pin.\nFROM ${from}\n`);
  const out = join(root, "catalog");
  const env: Record<string, string> = { PATH: `${bin}:${process.env.PATH}` };
  if (override !== undefined) env.FILAMENT_CATALOG_REFERENCE = override;
  const run = Bun.spawnSync(["sh", script, pin, out], { env });
  const asked = existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : [];
  const version = existsSync(join(out, "manifest.json"))
    ? JSON.parse(readFileSync(join(out, "manifest.json"), "utf8")).version
    : undefined;
  return { code: run.exitCode, stderr: run.stderr.toString(), manifest: asked[0], version, out };
}

describe("fetch-catalog.sh", () => {
  const repository = "ghcr.io/burdick-dev/filament-catalog";

  test("a tag and a digest fetch the manifest by its digest", () => {
    const run = fetchCatalog(`${repository}:2026.12.12.2@${digests["2026.12.12.2"]}`);
    expect(run.code).toBe(0);
    expect(run.manifest).toBe(`manifest ${repository}@${digests["2026.12.12.2"]}`);
    expect(run.version).toBe("2026.12.12.2");
  });

  test("a digest alone fetches by the digest", () => {
    const run = fetchCatalog(`${repository}@${digests["2026.12.12.3"]}`);
    expect(run.code).toBe(0);
    expect(run.manifest).toBe(`manifest ${repository}@${digests["2026.12.12.3"]}`);
    expect(run.version).toBe("2026.12.12.3");
  });

  test("a tag alone fetches by the tag", () => {
    const run = fetchCatalog(`${repository}:2026.12.12.3`);
    expect(run.code).toBe(0);
    expect(run.manifest).toBe(`manifest ${repository}:2026.12.12.3`);
    expect(run.version).toBe("2026.12.12.3");
  });

  test("a registry's port is not taken for a tag", () => {
    const run = fetchCatalog(`localhost:5000/filament-catalog:2026.12.12.2@${digests["2026.12.12.2"]}`);
    expect(run.code).toBe(0);
    expect(run.manifest).toBe(`manifest localhost:5000/filament-catalog@${digests["2026.12.12.2"]}`);
  });

  test("a tag that is not the version the digest's manifest names is refused, and the catalog kept", () => {
    const out = join(root, "catalog");
    const kept = {
      "manifest.json": JSON.stringify({ version: "kept" }),
      "catalog.sqlite.gz": "the catalog already there",
      "licenses/filament-catalog.txt": "its license",
    };
    mkdirSync(join(out, "licenses"), { recursive: true });
    for (const [name, data] of Object.entries(kept)) writeFileSync(join(out, name), data);
    const run = fetchCatalog(`${repository}:2026.12.12.3@${digests["2026.12.12.2"]}`);
    expect(run.code).not.toBe(0);
    expect(run.stderr).toContain("names version 2026.12.12.2 in its manifest");
    for (const [name, data] of Object.entries(kept)) expect(readFileSync(join(out, name), "utf8")).toBe(data);
  });

  test("a catalog of another schema's artifact type is refused, and nothing written", () => {
    const run = fetchCatalog(`${repository}:3@${digests["3"]}`);
    expect(run.code).not.toBe(0);
    expect(run.stderr).toContain(
      `${repository}:3@${digests["3"]} is application/vnd.burdick-dev.filament-catalog.v3, not ${artifactType}; this Prism3D reads only version 4 of the catalog`,
    );
    expect(existsSync(run.out)).toBe(false);
  });

  test("a reference with neither a tag nor a digest is refused", () => {
    const run = fetchCatalog(repository);
    expect(run.code).not.toBe(0);
    expect(run.stderr).toContain("names neither a tag nor a digest");
  });

  test("FILAMENT_CATALOG_REFERENCE takes the place of the pin", () => {
    const run = fetchCatalog(`${repository}:2026.12.12.2@${digests["2026.12.12.2"]}`, `${repository}:2026.12.12.3`);
    expect(run.code).toBe(0);
    expect(run.manifest).toBe(`manifest ${repository}:2026.12.12.3`);
    expect(run.version).toBe("2026.12.12.3");
  });

  test("an empty FILAMENT_CATALOG_REFERENCE leaves the pin", () => {
    const run = fetchCatalog(`${repository}:2026.12.12.2@${digests["2026.12.12.2"]}`, "");
    expect(run.code).toBe(0);
    expect(run.version).toBe("2026.12.12.2");
  });

  test("the repository's pin names a version and a digest", () => {
    const pinned = readFileSync(resolve(import.meta.dir, "../../docker/filament-catalog.Dockerfile"), "utf8");
    expect(pinned).toMatch(/^FROM ghcr\.io\/burdick-dev\/filament-catalog:[0-9.]+@sha256:[0-9a-f]{64}$/m);
  });
});
