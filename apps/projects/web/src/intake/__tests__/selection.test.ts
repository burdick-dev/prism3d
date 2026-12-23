import { afterEach, expect, test } from "bun:test";
import { LitElement } from "lit";
import { cleanupProjectsFixture } from "../../screen/__tests__/fixture";
import { listingProblem, missingSources, revisionProblem, single3mf } from "../file-problems";
import { groupAttempt } from "../import-attempts";
import { IntakeTransfer } from "../intake-transfer";
import { appendReview, entryLabel, removeEntry, reviewPlan, startReview } from "../review-plan";
import { inspectSelection } from "../selection";
import { file, fixture, grouped, history, original } from "./fixtures";

afterEach(cleanupProjectsFixture);

test("separately chosen designs with identical names and content retain both original files", async () => {
  const originals = [new File(["mesh"], "clip.stl"), new File(["mesh"], "clip.stl")];
  const selected = await inspectSelection(originals);
  expect(selected.map(({ name, size }) => ({ name, size }))).toEqual([
    { name: "clip.stl", size: 4 },
    { name: "clip.stl", size: 4 },
  ]);
  expect(selected[0]?.file).toBe(originals[0]);
  expect(selected[1]?.file).toBe(originals[1]);
});

test("the device limits the count and UTF-8 name length, not the original byte size", async () => {
  const name = `${"é".repeat(125)}.step`;
  const large = new File(["mesh"], name);
  Object.defineProperty(large, "size", { value: 2 ** 33 });
  expect(await inspectSelection([large])).toEqual([{ name, size: 2 ** 33, file: large }]);
  await expect(inspectSelection([])).rejects.toMatchObject({ code: "design_count" });
  await expect(inspectSelection([new File(["mesh"], `a${name}`)])).rejects.toMatchObject({ code: "invalid_name" });
});

test.each([
  ["incomplete.stl.CRDOWNLOAD", "unfinished"],
  ["notes.txt", "not_design"],
  ["leading/.hidden.stl", "invalid_name"],
])("an inadmissible %s cannot enter review", async (name, code) => {
  await expect(inspectSelection([new File(["mesh"], name)])).rejects.toMatchObject({ code });
});

test("review disambiguates matching names and removing a bundled member removes the entire archive", () => {
  const zip = file("parts.zip");
  const part = { name: "clip.stl", size: 3, file: zip, member: "Part/clip.stl" };
  const loose = { name: "plate.3mf", size: 4, file: file("plate.3mf") };
  const review = startReview([part, { ...part, member: "Cover/clip.stl" }, loose, loose]);
  const [first, , third, fourth] = review.entries;
  if (!first || !third || !fourth) throw new Error("Missing selection fixture");
  expect(entryLabel(third, review.entries)).toBe("plate.3mf (file 3)");
  expect(entryLabel(fourth, review.entries)).toBe("plate.3mf (file 4)");
  const remaining = removeEntry(review, first);
  expect(remaining?.entries.map(({ id }) => id)).toEqual([third.id, fourth.id]);
  expect(remaining?.initial).toBe(third.id);
  expect(() => appendReview(review, [part])).toThrow();
  expect(() =>
    appendReview(
      review,
      Array.from({ length: 32 }, () => loose),
    ),
  ).toThrow();
});

test("invalid download selections cannot become revision bytes or unbounded listing claims", () => {
  expect(listingProblem(`https://models.example/${"x".repeat(4096)}`)?.code).toBe("listing_too_long");
  expect(single3mf([file("bad.3mf.download")])?.code).toBe("unfinished");
  expect(single3mf([file(".3mf")])?.code).toBe("not_3mf");
  expect(single3mf([file("a.3mf"), file("b.3mf")])?.code).toBe("several");
  expect(revisionProblem(file("document.step"), "legacy-name")?.code).toBe("extension");
  expect(revisionProblem(file("legacy-name"), "legacy-name")).toBeNull();
});

test("chosen inputs cannot reference a missing edit parent or an unverified history", () => {
  const missing = {
    ...history,
    files: [
      {
        id: "file",
        file_name: original.file_name,
        kind: "print" as const,
        model_id: null,
        revisions: [{ ...original, parent_revision_id: "previous" }],
      },
    ],
  };
  expect(missingSources(missing, [original.id])).toBe(true);
  expect(missingSources(undefined, [original.id])).toBe(true);
  expect(missingSources(history, [original.id])).toBe(false);
});

test("individually valid credit can still exceed the grouped wire limit; no transfer is started", async () => {
  const files = Array.from({ length: 17 }, (_, i) => file(`part-${i}.obj`));
  const review = startReview(await inspectSelection(files));
  const reviewed = reviewPlan(
    {
      ...review,
      entries: review.entries.map((entry) => ({ ...entry, credit: { creator: "x".repeat(4096) } })),
    },
    "workshop",
  );
  const plan = reviewed.plan;
  if (!plan) throw new Error("Expected individually valid review");
  class TransferHost extends LitElement {}
  const api = fixture();
  const host = api.mount("test-project-transfer-host", TransferHost);
  const transfer = new IntakeTransfer(host);
  transfer.start(
    api.runtime,
    () => groupAttempt(plan, reviewed.files, "scope", "Workshop"),
    () => {
      throw new Error("Unsaved oversized request was reported as saved");
    },
  );
  expect(transfer.error?.code).toBe("invalid_plan");
  expect(transfer.pinned).toBeUndefined();
  expect(api.sent("POST", grouped)).toEqual([]);
});
