import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const checker = resolve(import.meta.dir, "../3mf-roundtrip.py");
const parts = {
  "[Content_Types].xml": "<Types/>",
  "_rels/.rels": "<Relationships/>",
  "3D/3dmodel.model": "<model/>",
  "Metadata/project_settings.config": '{"plates":2}',
  "Metadata/Über plate.png": "preview",
};

function python(code: string, ...args: string[]) {
  return Bun.spawnSync(["python3", "-c", code, ...args]);
}

function inFolder(run: (root: string) => void) {
  const root = mkdtempSync(join(tmpdir(), "prism3d-3mf-"));
  try {
    run(root);
  } finally {
    rmSync(root, { recursive: true });
  }
}

function makePackage(file: string, entries: [string, string][]) {
  const result = python(
    `import json, sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'x', zipfile.ZIP_DEFLATED) as package:
    for name, data in json.loads(sys.argv[2]):
        package.writestr(name, data.encode())`,
    file,
    JSON.stringify(entries),
  );
  expect(result.exitCode).toBe(0);
}

function run(original: string, rebuilt: string, revised?: string) {
  return Bun.spawnSync(["python3", checker, original, rebuilt, ...(revised ? ["--revision", revised] : [])]);
}

test("rebuilds the package from hashed parts without changing any part name or bytes", () => {
  inFolder((root) => {
    const original = join(root, "original.3mf");
    const rebuilt = join(root, "rebuilt.3mf");
    makePackage(original, Object.entries(parts));
    const result = run(original, rebuilt);

    expect(result.stderr.toString()).toBe("");
    expect(result.exitCode).toBe(0);
    expect(JSON.parse(result.stdout.toString()).round_trip.part_count).toBe(5);
    const contents = python(
      `import json, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as package:
    print(json.dumps({part: package.read(part).decode() for part in package.namelist()}))`,
      rebuilt,
    );
    expect(contents.exitCode).toBe(0);
    expect(JSON.parse(contents.stdout.toString())).toEqual(parts);
  });
});

test("counts new bytes once even when the revised package repeats or renames a part", () => {
  inFolder((root) => {
    const original = join(root, "original.3mf");
    const rebuilt = join(root, "rebuilt.3mf");
    const revised = join(root, "rearranged.3mf");
    makePackage(original, Object.entries(parts));
    const { "Metadata/Über plate.png": preview, ...kept } = parts;
    const changed = '{"plates":1}';
    makePackage(
      revised,
      Object.entries({
        ...kept,
        "Metadata/project_settings.config": changed,
        "Metadata/settings-copy.config": changed,
        "Metadata/new-preview.png": preview,
      }).reverse(),
    );
    const result = run(original, rebuilt, revised);

    expect(result.stderr.toString()).toBe("");
    expect(result.exitCode).toBe(0);
    expect(JSON.parse(result.stdout.toString()).revision).toEqual({
      unchanged_paths: ["3D/3dmodel.model", "[Content_Types].xml", "_rels/.rels"],
      changed_paths: ["Metadata/project_settings.config"],
      added_paths: ["Metadata/new-preview.png", "Metadata/settings-copy.config"],
      removed_paths: ["Metadata/Über plate.png"],
      reused_part_count: 4,
      part_count: 6,
      unique_part_bytes: 51,
      new_unique_part_bytes: 12,
    });
  });
});

test("rejects duplicate part names without producing a rebuilt package", () => {
  inFolder((root) => {
    const original = join(root, "original.3mf");
    const rebuilt = join(root, "rebuilt.3mf");
    makePackage(original, [...Object.entries(parts), ["3D/3dmodel.model", "other model"]]);

    const result = run(original, rebuilt);
    expect(result.exitCode).not.toBe(0);
    expect(result.stderr.toString()).toContain("Duplicate package part: 3D/3dmodel.model");
    expect(() => readFileSync(rebuilt)).toThrow();
  });
});

test("does not overwrite a previously rebuilt file", () => {
  inFolder((root) => {
    const original = join(root, "original.3mf");
    const rebuilt = join(root, "rebuilt.3mf");
    makePackage(original, Object.entries(parts));
    writeFileSync(rebuilt, "keep me");

    const result = run(original, rebuilt);
    expect(result.exitCode).not.toBe(0);
    expect(result.stderr.toString()).toContain("Output already exists");
    expect(readFileSync(rebuilt, "utf8")).toBe("keep me");
  });
});
