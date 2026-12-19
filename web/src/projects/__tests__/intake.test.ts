import { expect, test } from "bun:test";
import { type IntakeTarget, previewIntake, suggestGroups } from "../data/intake";
import { reviewStorage } from "../data/intake-rights";

const destination = { type: "existing", project_id: "p", generation: 5, location_revision: "r" } as const;
const older = {
  id: "older",
  file_name: "clip.step",
  origin: "local_upload" as const,
  saved_by: "writer",
  saved_at: "now",
  size: 1,
  sha256: null,
  derivation: null,
  parent_revision_id: null,
};
const file = {
  id: "one",
  kind: "exchange" as const,
  file_name: older.file_name,
  model_id: null,
  revisions: [older, { ...older, id: "later", parent_revision_id: older.id }],
};
const history = {
  generation: 5,
  models: [{ id: "top", name: "Clip" }],
  files: [file, { ...file, id: "two", revisions: [{ ...older, id: "other" }] }],
};
const current = { id: "p", location_revision: "r", history };

test("a suggested name match cannot substitute for an explicit grouping decision", () => {
  const entries = [
    { id: "one", name: "clip.step" },
    { id: "two", member: "print/clip.3mf" },
  ];
  const destination = { type: "new", initial_entry_id: "one" } as const;
  const targets = new Map<string, IntakeTarget>([["one", { type: "initial_model" }]]);
  expect(previewIntake(entries, destination, targets).plan).toBeNull();
  targets.set("two", { type: "project" });
  expect(previewIntake(entries, { type: "new", initial_entry_id: "missing" }, targets).plan).toBeNull();
  expect(previewIntake(entries, { type: "new", initial_entry_id: "two" }, targets).plan).toBeNull();
  const preview = previewIntake(entries, destination, targets);
  expect(preview.groups[0]?.entryIds).toEqual(["one", "two"]);
  expect(preview.plan).toEqual({
    destination,
    entries: [
      { id: "one", target: { type: "initial_model" } },
      { id: "two", member: "print/clip.3mf", target: { type: "project" } },
    ],
  });
});

test("existing project review preserves the exact parent and rejects duplicate entry IDs", () => {
  const target = { type: "revision", parent_revision_id: "older" } as const;
  const targets = new Map([["a", target]]);
  const entry = { id: "a", name: "clip.step" };
  expect(previewIntake([entry], destination, targets, current).plan).toEqual({
    destination,
    entries: [{ id: "a", target }],
  });
  expect(previewIntake([entry, entry], destination, targets, current).plan).toBeNull();
  expect(previewIntake([entry], { type: "new", initial_entry_id: "a" }, targets).plan).toBeNull();
});

test("one update per logical file even across branches, not one per filename or parent", () => {
  const selection = [
    { id: "a", name: "clip.step" },
    { id: "b", member: "parts/clip.STEP" },
  ];
  const review = (parent: string) =>
    previewIntake(
      selection,
      destination,
      new Map([
        ["a", { type: "revision", parent_revision_id: "older" }],
        ["b", { type: "revision", parent_revision_id: parent }],
      ]),
      current,
    );
  for (const parent of ["older", "later", "missing"]) expect(review(parent).plan).toBeNull();
  expect(review("other").plan?.entries.map((e) => e.id)).toEqual(["a", "b"]);
  expect(review("other").groups[0].modelIds).toEqual(["top"]);
});

test("existing actions require the reviewed project, binding, generation, model and compatible source", () => {
  const entry = { id: "a", name: "clip.step" };
  const targets = new Map<string, IntakeTarget>([["a", { type: "revision", parent_revision_id: "older" }]]);
  expect(previewIntake([entry], destination, targets).plan).toBeNull();
  for (const changed of [{ project_id: "elsewhere" }, { location_revision: "moved" }, { generation: 4 }]) {
    expect(previewIntake([entry], { ...destination, ...changed }, targets, current).plan).toBeNull();
  }
  expect(previewIntake([{ ...entry, name: "clip.obj" }], destination, targets, current).plan).toBeNull();
  targets.set("a", { type: "model", model_id: "missing" });
  expect(previewIntake([entry], destination, targets, current).plan).toBeNull();
  targets.set("a", { type: "model", model_id: "top" });
  expect(previewIntake([entry], destination, targets, current).plan).not.toBeNull();
  targets.set("a", { type: "initial_model" });
  expect(previewIntake([entry], destination, targets, current).plan).toBeNull();
  targets.set("a", { type: "project" });
  expect(previewIntake([entry], destination, targets, current).plan).not.toBeNull();
});

test("an allowed update cannot bypass a restricted edit parent in offline grouping", () => {
  const grant = { basis: "own_design", in_scope: true, uses: { remix: "allowed" } } as const;
  const revisions = [
    { ...older, permissions: { ...grant, uses: { remix: "restricted" as const } } },
    { ...older, id: "later", parent_revision_id: older.id, permissions: grant },
  ];
  const loaded = { ...current, history: { ...history, files: [{ ...file, revisions }] } };
  const targets = new Map<string, IntakeTarget>([["a", { type: "revision", parent_revision_id: "later" }]]);
  expect(previewIntake([{ id: "a", name: "clip.step" }], destination, targets, loaded).plan).toBeNull();
});

test("a reviewed Inbox selection binds the listed name and version without sending file data", () => {
  const source = {
    id: "a",
    kind: "inbox" as const,
    inbox: "Downloads",
    file: { name: "Clip.3mf", version: "v1", size: 23, modified_at: 7 },
  };
  const initial = { type: "new" as const, initial_entry_id: "a" };
  const targets = new Map<string, IntakeTarget>([["a", { type: "initial_model" }]]);
  const { groups, plan } = previewIntake([source], initial, targets);
  expect(groups[0].stem).toBe("clip");
  const permission = { basis: "own_design", uses: { managed_storage: "allowed", editable_copy: "allowed" } } as const;
  const review = reviewStorage(plan && { ...plan, location_id: "vault" }, new Map([["a", { permission }]]));
  expect(review.plan?.entries[0]).toEqual({
    id: "a",
    target: { type: "initial_model" },
    attribution: undefined,
    permission,
    inbox: { name: "Downloads", file_name: "Clip.3mf", version: "v1" },
  });
  for (const invalid of [{ version: "" }, { name: "../part.3mf" }, { name: "clip.step" }, { size: 0 }]) {
    expect(previewIntake([{ ...source, file: { ...source.file, ...invalid } }], initial, targets).plan).toBeNull();
  }
});

test("suggests related design formats by leaf stem without collapsing versions or choosing a parent", () => {
  const groups = suggestGroups([
    { id: "source", name: "Bracket.v2.FCStd" },
    { id: "old", name: "Bracket.v1.step" },
    { id: "exchange", name: "Exports/BRACKET.V2.step" },
    { id: "mesh", name: "bracket.v2.STL" },
  ]);
  expect(groups).toEqual([
    { stem: "bracket.v2", entryIds: ["source", "exchange", "mesh"], modelIds: [], ambiguous: false },
    { stem: "bracket.v1", entryIds: ["old"], modelIds: [], ambiguous: false },
  ]);
});

test("keeps duplicate names and alternate profiles distinct and flags the collision for review", () => {
  const groups = suggestGroups([
    { id: "a", name: "clip.3mf" },
    { id: "b", name: "clip.3mf" },
    { id: "c", name: "Variants/CLIP.3MF" },
  ]);
  expect(groups).toEqual([{ stem: "clip", entryIds: ["a", "b", "c"], modelIds: [], ambiguous: true }]);
});

test("shows every matching model rather than guessing between them", () => {
  const groups = suggestGroups(
    [
      { id: "a", name: "hinge.stl" },
      { id: "b", name: "lid.step" },
    ],
    [
      { id: "top", name: "Hinge" },
      { id: "bottom", name: "HINGE" },
      { id: "cover", name: "Lid" },
    ],
  );
  expect(groups).toEqual([
    { stem: "hinge", entryIds: ["a"], modelIds: ["top", "bottom"], ambiguous: true },
    { stem: "lid", entryIds: ["b"], modelIds: ["cover"], ambiguous: false },
  ]);
});
