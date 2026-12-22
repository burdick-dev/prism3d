import { expect, test } from "bun:test";
import { nth } from "../../__tests__/items";
import { designation, entry, type Review, reviewPlan } from "../data/import-review";

test("ZIP members share one source file, not entry identity, placement or credit", () => {
  const file = new File(["archive"], "hinge.zip");
  const entries = ["CAD/Hinge.FCStd", "Left/Hinge.step", "Right/Hinge.step", "Print/Hinge.3mf"].map((member) =>
    entry({ file, member, name: nth(member.split("/"), 1), size: 20 }),
  );
  const draft: Review = { title: "  Hinge ", entries, initial: nth(entries, 0).id };
  nth(entries, 2).credit = { creator: " Bo ", license: " " };
  nth(entries, 3).target = { type: "initial_model" };
  const { plan, files } = reviewPlan(draft, "home");
  expect(files.size).toBe(4);
  expect([...files.values()].every((source) => source === file)).toBe(true);
  expect(entries.map(designation)).toEqual(["Native CAD", "Exchange", "Exchange", "Print profile"]);
  expect(plan?.entries).toEqual([
    { id: nth(entries, 0).id, member: "CAD/Hinge.FCStd", target: { type: "initial_model" } },
    { id: nth(entries, 1).id, member: "Left/Hinge.step", target: { type: "project" } },
    { id: nth(entries, 2).id, member: "Right/Hinge.step", target: { type: "project" }, attribution: { creator: "Bo" } },
    { id: nth(entries, 3).id, member: "Print/Hinge.3mf", target: { type: "initial_model" } },
  ]);
  expect(plan?.destination).toEqual({ type: "new", initial_entry_id: nth(entries, 0).id, title: "Hinge" });
  expect(reviewPlan(draft, undefined).plan).toBeNull();
});

test("only a matching stem suggests the first model, without treating representations as updates", () => {
  const entries = ["Clip.step", "clip.stl", "Other.obj", "Clip-PLA.3mf"].map((name) =>
    entry({ file: new File([name], name), name, size: name.length }),
  );
  const review = { title: "", entries, initial: nth(entries, 0).id };
  const { plan } = reviewPlan(review, "workshop");
  expect(plan?.entries.map(({ target }) => target.type)).toEqual([
    "initial_model",
    "initial_model",
    "project",
    "project",
  ]);
  expect(entries.map(designation)).toEqual(["Exchange", "Mesh", "Mesh", "Print profile"]);
  nth(entries, 1).target = { type: "project" };
  expect(reviewPlan(review, "workshop").plan?.entries[1]?.target.type).toBe("project");
});
