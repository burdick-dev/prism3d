import { expect, test } from "bun:test";
import { previewIntake } from "../data/intake";
import { creditPlan } from "../data/intake-credit";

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

test("only invalid supplied credit prevents a complete group from being prepared", () => {
  for (const attribution of [
    { source_url: "https://user:pass@example.org/" },
    { source_url: "https://example.org/\u007f" },
    { license_url: "https://example.org/\u0001" },
    { creator: "   " },
    { profile_author: "A\0B" },
    { license: "é".repeat(2049) },
  ]) {
    const credits = new Map([["profile", { attribution }]]);
    expect(creditPlan(plan, credits)).toEqual({ blocked: ["profile"], plan: null });
  }
});

test("a destination and grouping are required but credit is optional", () => {
  expect(creditPlan(plan, new Map()).plan).toStrictEqual(plan);
  expect(creditPlan(null, new Map()).plan).toBeNull();
  expect(creditPlan(plan && { ...plan, location_id: "" }, new Map()).plan).toBeNull();
});

test("clearing an optional credit field does not block or discard the remaining attribution", () => {
  const attribution = { creator: "Designer", license: undefined, source_url: undefined };
  const result = creditPlan(plan, new Map([["profile", { attribution }]]));
  expect(result.blocked).toEqual([]);
  expect(JSON.parse(JSON.stringify(result.plan)).entries[1].attribution).toEqual({ creator: "Designer" });
});

test("credit stays with its exact entry without forwarding old declarations", () => {
  const attribution = { creator: "Designer", profile_author: "Author", license: "Personal use" };
  const legacy = { attribution, permission: { basis: "permission", evidence: { reference: "Private letter" } } };
  expect(creditPlan(plan, new Map([["profile", legacy]])).plan).toStrictEqual({
    destination: { type: "new", initial_entry_id: "cad" },
    location_id: "storage",
    entries: [
      { id: "cad", target: { type: "initial_model" } },
      { id: "profile", member: "PLA/bracket.3mf", target: { type: "initial_model" }, attribution },
    ],
  });
});
