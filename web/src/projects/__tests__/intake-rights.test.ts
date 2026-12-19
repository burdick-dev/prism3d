import { expect, test } from "bun:test";
import { previewIntake } from "../data/intake";
import { type EntryReview, reviewStorage } from "../data/intake-rights";

const selection = [
  { id: "cad", name: "bracket.step" },
  { id: "profile", member: "PLA/bracket.3mf" },
];
const { plan: grouping } = previewIntake(
  selection,
  { type: "new", initial_entry_id: "cad" },
  new Map(selection.map(({ id }) => [id, { type: "initial_model" } as const])),
);
const plan = grouping && { ...grouping, location_id: "storage" };
const uses = { managed_storage: "allowed", editable_copy: "allowed" } as const;
const own: EntryReview = { permission: { basis: "own_design", uses } };
const permission = {
  attribution: { creator: "Designer", profile_author: "Author", license: "License text" },
  permission: { basis: "permission", evidence: { granted_by: "Designer", reference: "Private letter" }, uses },
} satisfies EntryReview;

test("review is local and a missing, restricted or unsupported decision withholds the entire selection", () => {
  for (const profile of [
    undefined,
    { attribution: { license: "CC0" } },
    { permission: { basis: "permission", uses } },
    { ...permission, attribution: { source_url: "https://user:pass@example.org/" } },
    { ...permission, attribution: { source_url: "https://example.org/\u007f" } },
    { ...permission, attribution: { license_url: "https://example.org/\u0001" } },
    { ...permission, attribution: { creator: "   " } },
    { permission: { ...permission.permission, evidence: { granted_by: "A", reference: "" } } },
    { permission: { ...permission.permission, uses: { managed_storage: "allowed" } } },
    { permission: { ...permission.permission, uses: { ...uses, editable_copy: "restricted" } } },
  ] satisfies (EntryReview | undefined)[]) {
    const reviews = new Map<string, EntryReview>([["cad", own]]);
    if (profile) reviews.set("profile", profile);
    expect(reviewStorage(plan, reviews)).toEqual({ blocked: ["profile"], plan: null });
  }
});

test("a completed review binds claims to exact entries and grants no action not named", () => {
  const reviews = new Map<string, EntryReview>([
    ["profile", permission],
    ["cad", own],
  ]);
  const approved = reviewStorage(plan, reviews);
  expect(approved.blocked).toEqual([]);
  expect(approved.plan?.entries[1]).toEqual({
    id: "profile",
    member: "PLA/bracket.3mf",
    target: { type: "initial_model" },
    ...permission,
  });
  expect(approved.plan?.storage_basis).toBe("reviewed");
  expect(approved.plan?.entries[0]?.permission?.uses.zip_export).toBeUndefined();
  expect(reviewStorage(null, reviews).plan).toBeNull();
});
