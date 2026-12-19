import { expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import { detail, history, mesh, openProject, project, scan } from "./directory-fixtures";

const path = `${detail}/snapshots`;
const summary = {
  id: "saved",
  name: "First assembly",
  created_by: "Alex",
  created_at: "2026-04-03T13:12:11Z",
  generation: 3,
  release: true,
  file_count: 2,
  description: "Fits the narrow desk",
};
const clip = {
  id: "part",
  file_name: "clip.obj",
  revision_id: "clip",
  revision_number: 1,
  size: 2000,
  kind: "mesh",
  origin: "local_upload",
  model_id: "clamp",
  sha256: mesh.sha256,
  parent_revision_id: null,
  derivation: null,
};
const original = {
  ...clip,
  id: "plate",
  file_name: "old.3mf",
  revision_id: "import",
  model_id: null,
  kind: "print",
  origin: "manual_import",
  size: null,
  sha256: null,
};
const plate = {
  ...original,
  file_name: "plate.3mf",
  revision_id: "rev2",
  revision_number: 2,
  parent_revision_id: "import",
  origin: "parent",
  size: 1500,
  sha256: "b".repeat(64),
  derivation: { revision_ids: ["clip"], tool: "Studio", settings: "Fine" },
};
const saved = {
  ...summary,
  project_id: project.id,
  title: project.title,
  creator: null,
  source_url: project.source_url,
  license: null,
  models: [{ id: "clamp", name: "Clasp" }],
  files: [clip, plate],
  dependencies: [original],
};
const alternate = { ...summary, id: "later", name: "Second assembly" };

async function browse(files = history.files) {
  const { user, api } = openProject({ status: 404 }, false, { ...history, files, generation: 7 });
  api.route(`GET ${path}`, { body: { snapshots: [alternate, summary] } });
  api.route(`GET ${path}/saved`, { body: saved });
  const toggle = await screen.findByRole("button", { name: "Snapshots", expanded: false });
  expect(api.sent("GET", path)).toHaveLength(0);
  await user.click(toggle);
  const section = within(await screen.findByRole("region", { name: "Snapshots" }));
  const view = await section.findByRole("button", { name: "View snapshot First assembly" });
  expect(api.sent("GET", `${path}/saved`)).toHaveLength(0);
  return { user, api, section, view };
}

test("readers open captured groups and download exact revisions, legacy parents and a ZIP on demand", async () => {
  const { user, api, section, view } = await browse();
  await user.click(view);
  await section.findByRole("heading", { name: "First assembly" });
  expect(section.getByText(summary.description)).toBeTruthy();
  expect(section.getAllByText(/Alex/).length).toBeGreaterThan(0);
  expect(section.getAllByRole("time")[0].getAttribute("datetime")).toBe(summary.created_at);
  expect(section.getAllByText("Release").length).toBeGreaterThan(0);
  const group = within(section.getByRole("region", { name: "Clasp" }));
  expect(group.getByText(/2 kB/)).toBeTruthy();
  expect(group.getByRole("link", { name: "Download clip.obj, revision 1" }).getAttribute("href")).toBe(
    `${detail}/revisions/clip/original`,
  );
  expect(section.getByRole("link", { name: "Download plate.3mf, revision 2" }).getAttribute("href")).toBe(
    `${detail}/revisions/rev2/original`,
  );
  const dependencies = within(section.getByRole("region", { name: "Dependencies" }));
  expect(dependencies.getByRole("link", { name: /rebuilt old.3mf, revision 1/i }).getAttribute("href")).toBe(
    `${detail}/revisions/import/download`,
  );
  expect(section.getByRole("link", { name: "Download ZIP" }).getAttribute("href")).toBe(`${path}/saved/download`);
  expect(section.getByText(/before sharing/i)).toBeTruthy();
  expect(section.queryByRole("textbox")).toBeNull();
  expect(section.queryByRole("button", { name: /release|restore|create/i })).toBeNull();
  expect(api.sent("POST", scan)).toHaveLength(0);
});

test("unreviewed historical inputs are named when their ZIP permission is unknown", async () => {
  const { user, api, section, view } = await browse();
  const permissions = { basis: "permission", uses: { zip_export: "allowed" } };
  const files = saved.files.map((file) => ({ ...file, permissions }));
  api.route(`GET ${path}/saved`, { body: { ...saved, files, zip_export: "unknown" } });
  await user.click(view);
  expect(await section.findByText(/ZIP export.*unknown.*historical dependency.*old.3mf, revision 1/i)).toBeTruthy();
  expect(section.queryByRole("link", { name: "Download ZIP" })).toBeNull();
});

test("a historical input can prevent ZIP export without hiding its credits or individual download", async () => {
  const { user, api, section, view } = await browse();
  const attribution = {
    method: "download",
    acquired_at: "2026-03-09T10:00:00Z",
    user: { creator: "River", source_url: "https://www.printables.com/model/41" },
    embedded: { profile_author: "Sam" },
  };
  const permissions = { basis: "permission", uses: { zip_export: "restricted" } };
  const dependencies = [{ ...original, attribution, permissions }];
  const files = [{ ...clip, permissions: { basis: "own_design", uses: { zip_export: "allowed" } } }, plate];
  api.route(`GET ${path}/saved`, { body: { ...saved, files, dependencies, zip_export: "restricted" } });
  await user.click(view);
  const older = within(await section.findByRole("region", { name: "Dependencies" }));
  expect(section.queryAllByRole("link", { name: "Download ZIP" }).length).toBe(0);
  expect(section.getByText(/ZIP export.*restricted.*historical dependency.*old.3mf, revision 1/i)).toBeTruthy();
  expect(older.getByRole("link", { name: /download rebuilt old.3mf/i })).toBeTruthy();
  await user.click(older.getByText(/attribution and permissions/i));
  expect(older.getByRole("row", { name: "Creator River Unknown" })).toBeTruthy();
  const source = older.getByRole("link", { name: "Open listing on Printables" });
  expect(source.getAttribute("href")).toBe(attribution.user.source_url);
  expect(source.getAttribute("rel")).toContain("noreferrer");
  expect(source.getAttribute("target")).toBe("_blank");
  expect(older.getByRole("row", { name: "Profile author Unknown Sam" })).toBeTruthy();
  expect(older.getByText(/ZIP export: restricted/)).toBeTruthy();
  const selected = within(section.getByRole("region", { name: "Clasp" }));
  await user.click(selected.getByText(/attribution and permissions/i));
  expect(selected.getByText(/own design/i)).toBeTruthy();
  expect(selected.getByText(/ZIP export: allowed/)).toBeTruthy();
});

test("a missing snapshot never displays the previous selection or upstream error text", async () => {
  const { user, api, section, view } = await browse();
  await user.click(view);
  await section.findByRole("link", { name: "Download ZIP" });
  api.route(`GET ${path}/later`, { status: 404, body: { error: "private server path" } });
  await user.click(section.getByRole("button", { name: "View snapshot Second assembly" }));
  expect((await section.findByRole("alert")).textContent).toMatch(/unavailable/i);
  expect(section.queryByText(/private server path/)).toBeNull();
  expect(section.queryByRole("link", { name: "Download ZIP" })).toBeNull();
  api.route(`GET ${path}/later`, { body: { ...saved, ...alternate } });
  await user.click(section.getByRole("button", { name: "Try again" }));
  expect(await section.findByRole("heading", { name: "Second assembly" })).toBeTruthy();
});

test("legacy histories without a generation keep their original download and offer no snapshots", async () => {
  openProject({ status: 404 });
  await screen.findByRole("group", { name: "clip.obj, revision 1" });
  expect(screen.getByRole("link", { name: "Download 3MF" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Snapshots" })).toBeNull();
});

test("comparison uses the last saved revision and reports a model rename even without a new save", async () => {
  const [first, second] = history.files;
  const latest = { ...first.revisions[0], id: "final", file_name: "final.3mf" };
  const { user, section, view, api } = await browse([{ ...first, revisions: [...first.revisions, latest] }, second]);
  await user.click(view);
  const compare = await section.findByRole("combobox", { name: "Compare with" });
  await user.selectOptions(compare, "Current project");
  const changes = within(section.getByRole("region", { name: "Changes" }));
  expect(changes.getByText(/Changed model: Clasp → Clamp/)).toBeTruthy();
  expect(changes.getByText(/Changed: clip.obj, revision 1.*model renamed/i)).toBeTruthy();
  expect(changes.getByText(/Changed: plate.3mf, revision 2.*final.3mf, revision 2/)).toBeTruthy();
  expect(api.sent("GET", `${path}/later`)).toHaveLength(0);
  api.route(`GET ${path}/later`, { body: { ...saved, ...alternate } });
  await user.selectOptions(compare, "Second assembly");
  expect(await changes.findByText(/no changes/i)).toBeTruthy();
});

test("snapshot comparison distinguishes same-named files by ID and shows assignment and derivation changes", async () => {
  const { user, section, view, api } = await browse();
  await user.click(view);
  const compare = await section.findByRole("combobox", { name: "Compare with" });
  const added = { ...clip, id: "other", revision_id: "second", model_id: null };
  api.route(`GET ${path}/later`, {
    body: {
      ...saved,
      ...alternate,
      models: [{ id: "extra", name: "Empty" }],
      files: [{ ...clip, model_id: null }, { ...plate, derivation: null }, added],
    },
  });
  await user.selectOptions(compare, "Second assembly");
  const changes = within(section.getByRole("region", { name: "Changes" }));
  expect(await changes.findByText(/Added: clip.obj, revision 1/)).toBeTruthy();
  expect(changes.getByText(/Changed: clip.obj.*Clasp.*Project files.*assignment/i)).toBeTruthy();
  expect(changes.getByText(/Changed: plate.3mf.*derivation/i)).toBeTruthy();
  expect(changes.getByText(/Added model: Empty/)).toBeTruthy();
  expect(changes.getByText(/Removed model: Clasp/)).toBeTruthy();
});

test("a missing file is removed, not silently substituted with its dependency", async () => {
  const { user, section, view, api } = await browse();
  await user.click(view);
  const compare = await section.findByRole("combobox", { name: "Compare with" });
  api.route(`GET ${path}/later`, {
    body: { ...saved, ...alternate, models: [...saved.models, { id: "spare", name: "Spare" }], files: [clip] },
  });
  await user.selectOptions(compare, "Second assembly");
  expect(await section.findByText(/Removed: plate.3mf, revision 2/)).toBeTruthy();
  expect(section.getByText(/Added model: Spare/)).toBeTruthy();
});

test("a model-only change is visible without any changed files", async () => {
  const { user, section, view, api } = await browse();
  await user.click(view);
  const compare = await section.findByRole("combobox", { name: "Compare with" });
  api.route(`GET ${path}/later`, {
    body: { ...saved, ...alternate, models: [...saved.models, { id: "empty", name: "Unused" }] },
  });
  await user.selectOptions(compare, "Second assembly");
  expect(await section.findByText("Added model: Unused")).toBeTruthy();
  expect(section.queryByText(/no changes/i)).toBeNull();
});

test("ZIP limits count older dependencies and leave individual revision downloads available", async () => {
  const { user, section, view, api } = await browse();
  const dependencies = Array.from({ length: 8 }, (_, index) => ({
    ...clip,
    revision_id: `older-${index}`,
    revision_number: index + 1,
    file_name: "older.obj",
    size: 64 * 1024 * 1024,
  }));
  // At exactly 512 MiB of known inputs there is no room for the manifest.
  api.route(`GET ${path}/saved`, { body: { ...saved, files: [original], dependencies } });
  await user.click(view);
  expect(await section.findByText(/too large for a zip/i)).toBeTruthy();
  expect(section.queryByRole("link", { name: "Download ZIP" })).toBeNull();
  expect(section.getByRole("link", { name: "Download older.obj, revision 8" }).getAttribute("href")).toBe(
    `${detail}/revisions/older-7/original`,
  );
});

test("captured inputs show their tool and settings and duplicate downloads are distinguishable", async () => {
  const { user, section, view, api } = await browse();
  const other = { ...clip, id: "other", revision_id: "second" };
  api.route(`GET ${path}/saved`, { body: { ...saved, files: [clip, plate, other] } });
  await user.click(view);
  await section.findByRole("heading", { name: "First assembly" });
  expect(section.getByText(/Studio.*Fine/)).toBeTruthy();
  expect(section.getByRole("link", { name: /Download clip.obj, revision 1.*second/ }).getAttribute("href")).toBe(
    `${detail}/revisions/second/original`,
  );
});
