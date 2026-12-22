import { expect, test } from "bun:test";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { getSnapshotChoices, resolveReference } from "../data/design-references";
import { LibraryReadError } from "../data/library-api";
import { detail, history, mesh, project } from "./directory-fixtures";

const signal = new AbortController().signal;
const target = { project_id: project.id };
const files = `GET ${detail}/files`;
const routes = { [`GET ${detail}`]: { body: project }, [files]: { body: history } };

async function unavailable(request: Promise<unknown>) {
  const error = await request.catch((reason: unknown) => reason);
  expect(error).toBeInstanceOf(LibraryReadError);
  expect(error).toMatchObject({ status: 404 });
}

async function failedWithoutLeaking(request: Promise<unknown>) {
  const error = await request.catch((reason: unknown) => reason);
  expect(error).toBeInstanceOf(Error);
  expect(error).not.toBeInstanceOf(LibraryReadError);
  expect(String(error)).not.toContain("private data"); // allow-text-assert: proves the server's private detail is absent
}

test("project links encode the exact project and never reuse its details after access is lost", async () => {
  const saved = { ...project, id: "desk/1" };
  const link = { project_id: saved.id };
  const route = "GET /api/projects/library/desk%2F1";
  const api = fakeApi({ [route]: { body: saved } });
  expect(await resolveReference(link, signal)).toEqual({
    project: saved,
    label: "Project",
    selection: "Desk bracket",
    href: "/library/desk%2F1",
  });
  api.route(route, { status: 404 });
  await unavailable(resolveReference(link, signal));
});

test("a different project is unavailable; malformed project data is not evidence of lost access", async () => {
  const api = fakeApi({ [`GET ${detail}`]: { body: { ...project, id: "different" } } });
  await unavailable(resolveReference(target, signal));
  for (const body of [{ ...project, title: " " }, { ...project, id: null }, null]) {
    api.route(`GET ${detail}`, { body });
    await failedWithoutLeaking(resolveReference(target, signal));
  }
});

test("the model link follows its ID, not the first group or a stale name", async () => {
  const model = { id: "hinge#2", name: "Leaf" };
  const link = { ...target, model_id: model.id };
  const api = fakeApi({ ...routes, [files]: { body: { ...history, models: [...history.models, model] } } });
  expect(await resolveReference(link, signal)).toEqual({
    project,
    label: "Model",
    selection: "Leaf",
    href: "/library/bracket#model-hinge%232",
  });
  api.route(files, { body: history });
  await unavailable(resolveReference(link, signal));
});

test("the linked save keeps its own name, number and size after a newer revision", async () => {
  const second = { ...mesh, id: "save/2", file_name: "wide.obj", size: 3500 };
  const latest = { ...mesh, id: "latest", file_name: "narrow.obj" };
  const part = { ...nth(history.files, 1), file_name: latest.file_name, revisions: [mesh, second, latest] };
  fakeApi({ ...routes, [files]: { body: { ...history, files: [part] } } });
  expect(await resolveReference({ ...target, revision_id: second.id }, signal)).toEqual({
    project,
    label: "File revision",
    selection: "Clamp · wide.obj, revision 2 · 3.5 kB",
    href: "/library/bracket#revision-save%2F2",
  });
  await unavailable(resolveReference({ ...target, revision_id: part.id }, signal));
});

test("legacy saves without sizes keep the disambiguated revision choice", async () => {
  const part = history.files[1];
  const other = { ...part, id: "other", revisions: [{ ...mesh, id: "copy", size: null }] };
  fakeApi({ ...routes, [files]: { body: { ...history, files: [part, other] } } });
  const result = await resolveReference({ ...target, revision_id: "copy" }, signal);
  expect(result.selection).toBe("Clamp · clip.obj, revision 1 · copy");
});

test("malformed model and revision records cannot become selection text", async () => {
  const api = fakeApi({ ...routes, [files]: { body: { ...history, models: [{ id: "clamp", name: " " }] } } });
  await failedWithoutLeaking(resolveReference({ ...target, model_id: "clamp" }, signal));
  const broken = { ...nth(history.files, 1), revisions: [{ ...mesh, file_name: null }] };
  api.route(files, { body: { ...history, files: [broken] } });
  await failedWithoutLeaking(resolveReference({ ...target, revision_id: mesh.id }, signal));
});

test("a failed history read returns neither a substitute project nor raw transport details", async () => {
  fakeApi({ ...routes, [files]: () => Promise.reject(new TypeError("private data")) });
  await failedWithoutLeaking(resolveReference({ ...target, revision_id: mesh.id }, signal));
});

test("an aborted reference read keeps the caller's cancellation reason", async () => {
  const controller = new AbortController();
  const reason = new Error("Left this design");
  fakeApi({
    ...routes,
    [files]: () => {
      controller.abort(reason);
      return { body: history };
    },
  });
  await expect(resolveReference({ ...target, revision_id: mesh.id }, controller.signal)).rejects.toBe(reason);
});

const summary = {
  id: "fit/1",
  name: "First assembly",
  description: null,
  created_by: "Alex",
  created_at: "2026-04-03T13:12:11Z",
  generation: 5,
  release: true,
  file_count: 2,
};
const snapshot = { ...target, snapshot_id: summary.id };
const snapshots = `GET ${detail}/snapshots`;
const capture = `${snapshots}/fit%2F1`;
const clip = { ...mesh, id: "part", kind: "mesh", model_id: "clamp", revision_id: "clip", revision_number: 1 };
const plate = { ...clip, id: "plate", revision_id: "old", file_name: "plate.3mf", revision_number: 2 };
const saved = {
  ...summary,
  ...target,
  title: project.title,
  creator: null,
  license: null,
  source_url: project.source_url,
  models: history.models,
  files: [clip, plate],
  dependencies: [{ ...plate, file_name: "original.3mf", revision_id: "import", revision_number: 1 }],
};

test("snapshot links name only frozen selections, not current replacements or dependencies", async () => {
  fakeApi({ ...routes, [capture]: { body: saved } });
  expect(await resolveReference(snapshot, signal)).toEqual({
    project,
    label: "Snapshot",
    selection: "First assembly · clip.obj, revision 1; plate.3mf, revision 2",
    href: "/library/bracket#snapshot-fit%2F1",
  });
});

test("large snapshots summarize the remaining selected files", async () => {
  const parts = Array.from({ length: 10 }, (_, i) => ({
    ...clip,
    id: `part-${i}`,
    revision_id: `save-${i}`,
    file_name: `clip-${i}.obj`,
  }));
  fakeApi({ ...routes, [capture]: { body: { ...saved, files: parts, file_count: 10 } } });
  const { selection } = await resolveReference(snapshot, signal);
  expect(selection).toBe(
    "First assembly · clip-0.obj, revision 1; clip-1.obj, revision 1; clip-2.obj, revision 1; +7 more",
  );
});

test("a mismatched snapshot ID or parent project cannot resolve", async () => {
  for (const body of [
    { ...saved, id: "second" },
    { ...saved, project_id: "second" },
  ]) {
    fakeApi({ ...routes, [capture]: { body } });
    await unavailable(resolveReference(snapshot, signal));
  }
});

test("incomplete snapshot data cannot be presented as exact saved revisions", async () => {
  for (const body of [
    { ...saved, name: "" },
    { ...saved, files: [clip] },
    { ...saved, files: [clip, { ...plate, revision_number: 0 }] },
    { ...saved, files: [clip, { ...plate, file_name: " " }] },
  ]) {
    fakeApi({ ...routes, [capture]: { body } });
    await failedWithoutLeaking(resolveReference(snapshot, signal));
  }
});

test("the picker receives a fresh validated snapshot list in server order", async () => {
  const latest = { ...summary, id: "second", name: "Second assembly" };
  const api = fakeApi({ [snapshots]: { body: { snapshots: [latest, summary] } } });
  expect(await getSnapshotChoices(project.id, signal)).toEqual([latest, summary]);
  api.route(snapshots, { body: { snapshots: [latest, { ...summary, created_at: "not a date" }] } });
  await failedWithoutLeaking(getSnapshotChoices(project.id, signal));
  api.route(snapshots, { status: 404 });
  await unavailable(getSnapshotChoices(project.id, signal));
});
