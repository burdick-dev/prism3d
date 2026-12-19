import { expect, test } from "bun:test";
import { type IntakeTarget, previewIntake, suggestGroups } from "../data/intake";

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
  const destination = { type: "existing", project_id: "p", generation: 5, location_revision: "r" } as const;
  const target = { type: "revision", parent_revision_id: "older" } as const;
  const targets = new Map([["a", target]]);
  const entry = { id: "a", name: "clip.step" };
  expect(previewIntake([entry], destination, targets).plan).toEqual({ destination, entries: [{ id: "a", target }] });
  expect(previewIntake([entry, entry], destination, targets).plan).toBeNull();
  expect(previewIntake([entry], { type: "new", initial_entry_id: "a" }, targets).plan).toBeNull();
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
