import { expect, test } from "bun:test";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { nth } from "../../__tests__/items";
import type { FileRevision, ProjectFile, ProjectHistory } from "../data/file-api";
import { filesKey } from "../data/use-library";
import { FileDialogs } from "../library/file-dialogs";
import { TraceAction } from "../trace/trace-action";
import { traceRevision } from "../trace/trace-revision";
import { mesh, project } from "./directory-fixtures";

function save(id: string, file_name: string, inputs: string[] = [], tool: string | null = null) {
  return {
    ...mesh,
    id,
    file_name,
    origin: "local_upload",
    derivation: inputs.length ? { revision_ids: inputs, tool, settings: null } : null,
  } satisfies FileRevision;
}

function file(kind: ProjectFile["kind"], first: FileRevision, ...edits: FileRevision[]): ProjectFile {
  return { id: `file-${first.id}`, model_id: null, kind, file_name: first.file_name, revisions: [first, ...edits] };
}

const cad = save("cad", "hinge.FCStd");
const model = save("part", "hinge.stl", ["cad"], "FreeCAD");
const plate = save("plate", "hinge.3mf", ["part"], "OrcaSlicer");
const slice = save("slice", "hinge.gcode", ["plate"], "PrusaSlicer");
const chain: ProjectHistory = {
  models: [{ id: "lid", name: "Lid" }],
  files: [
    { ...file("source", cad), model_id: "lid" },
    file("mesh", model, { ...save("later", "hinge.stl"), origin: "parent", parent_revision_id: model.id }),
    file("print", plate),
    file("sliced", slice),
  ],
};

async function trace(revision: FileRevision, history = chain, number = 1) {
  const user = userEvent.setup();
  const client = new QueryClient();
  client.setQueryData(filesKey(project.id), history);
  render(
    <QueryClientProvider client={client}>
      <FileDialogs>
        <TraceAction project={{ ...project, can_move: false }} revision={revision} number={number} />
      </FileDialogs>
    </QueryClientProvider>,
  );
  const trigger = screen.getByRole("button", { name: `Trace ${revision.file_name}, revision ${number}` });
  await user.click(trigger);
  const dialog = within(screen.getByRole("dialog", { name: "Revision lineage" }));
  return { user, dialog, trigger };
}

test("a reader sees every recorded step back to CAD, not a later mesh save", async () => {
  const { dialog } = await trace(slice);
  expect(dialog.getByRole("heading", { name: "Project files · hinge.gcode, revision 1" })).toBeTruthy();
  expect(dialog.getByText("PrusaSlicer")).toBeTruthy();
  const inputs = within(dialog.getByRole("list", { name: "Input chain" }));
  const steps = inputs.getAllByRole("listitem");
  expect(steps).toHaveLength(3);
  expect(
    within(nth(steps, 0)).getByRole("button", { name: "Follow Project files · hinge.3mf, revision 1" }),
  ).toBeTruthy();
  expect(within(nth(steps, 0)).getByText("OrcaSlicer")).toBeTruthy();
  expect(
    within(nth(steps, 1)).getByRole("button", {
      name: "Follow Project files · hinge.stl, revision 1",
      description: /2 steps back.*FreeCAD.*Used in Project files · hinge.3mf, revision 1/,
    }),
  ).toBeTruthy();
  expect(within(nth(steps, 1)).getByText("FreeCAD")).toBeTruthy();
  expect(within(nth(steps, 2)).getByRole("button", { name: "Follow Lid · hinge.FCStd, revision 1" })).toBeTruthy();
  expect(dialog.queryByText(/revision 2/)).toBeNull();
});

test("following a step reveals its direct outputs and opens the selected revision in history", async () => {
  const { user, dialog } = await trace(slice);
  await user.click(dialog.getByRole("button", { name: /Follow .*hinge.stl/ }));
  const selected = dialog.getByRole("heading", { name: "Project files · hinge.stl, revision 1" });
  expect(document.activeElement).toBe(selected);
  const outputs = within(dialog.getByRole("list", { name: "Direct outputs" }));
  expect(outputs.getAllByRole("listitem")).toHaveLength(1);
  expect(outputs.getByText("OrcaSlicer")).toBeTruthy();
  await user.click(outputs.getByRole("button", { name: /Follow .*hinge.3mf/ }));
  expect(dialog.getByRole("heading", { name: "Project files · hinge.3mf, revision 1" })).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Open in history" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(window.location.hash).toBe("#revision-plate");
});

test("the same file's edit parent is separate, with no inherited inputs or outputs", async () => {
  const edit = nth(nth(chain.files, 1).revisions, 1);
  const { user, dialog, trigger } = await trace(edit, chain, 2);
  expect(dialog.getByText("Edit parent: Project files · hinge.stl, revision 1")).toBeTruthy();
  expect(dialog.getByText("No recorded inputs.")).toBeTruthy();
  expect(dialog.getByText("No recorded outputs.")).toBeTruthy();
  expect(dialog.queryByRole("button", { name: /Follow/ })).toBeNull();
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(trigger);
  expect(window.location.hash).toBe("");
});

test("a shared input appears once and identifies both outputs even with matching filenames", async () => {
  const other = save("other", "hinge.stl", ["cad"], "FreeCAD 2");
  const pair = save("pair", "pair.3mf", ["other", "part"]);
  const history = { ...chain, files: [...chain.files, file("mesh", other), file("print", pair)] };
  const { dialog, user } = await trace(pair, history);
  const steps = within(dialog.getByRole("list", { name: "Input chain" })).getAllByRole("listitem");
  expect(steps).toHaveLength(3);
  const label = "Project files · hinge.stl, revision 1";
  expect(within(nth(steps, 0)).getByRole("button", { name: `Follow ${label} · other` })).toBeTruthy();
  expect(within(nth(steps, 1)).getByRole("button", { name: `Follow ${label} · part` })).toBeTruthy();
  expect(nth(steps, 2).textContent).toContain(`Used in ${label} · other`);
  expect(nth(steps, 2).textContent).toContain(`${label} · part`);
  await user.click(dialog.getByRole("button", { name: /Follow .*FCStd/ }));
  expect(dialog.getByRole("heading", { name: "Lid · hinge.FCStd, revision 1" })).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Back to start" }));
  expect(dialog.getByRole("heading", { name: "Project files · pair.3mf, revision 1" })).toBeTruthy();
});

test("an unresolved input is identified, not presented as an empty chain", async () => {
  const { dialog } = await trace(slice, { files: [file("sliced", slice)] });
  expect(dialog.getByText("Unavailable input: plate")).toBeTruthy();
  expect(dialog.queryByText("No recorded inputs.")).toBeNull();
  expect(dialog.queryByRole("button", { name: /Follow/ })).toBeNull();
});

test("a stale selection never substitutes another save or offers to open a missing revision", async () => {
  const { dialog } = await trace(model, { files: [file("source", cad)] });
  expect(dialog.getByRole("alert").textContent).toContain("unavailable");
  expect(dialog.queryByRole("button", { name: "Open in history" })).toBeNull();
});

test("following a revision reveals its own recorded settings", async () => {
  const revised = { ...plate, derivation: { revision_ids: ["part"], tool: null, settings: "15% infill" } };
  const { dialog, user } = await trace(slice, { files: [file("sliced", slice), file("print", revised)] });
  expect(dialog.queryByText("15% infill")).toBeNull();
  await user.click(dialog.getByRole("button", { name: /Follow .*hinge.3mf/ }));
  expect(dialog.getByText("15% infill")).toBeTruthy();
});

test("a cyclic input chain visits each revision at its shortest distance and excludes the start", () => {
  const a = save("a", "a.step", ["b", "c"]);
  const b = save("b", "b.step", ["c"]);
  const c = save("c", "c.step", ["d"]);
  const d = save("d", "d.step", ["a"]);
  const history = { files: [a, b, c, d].map((revision) => file("exchange", revision)) };
  const inputs = traceRevision(history, "a")?.inputs;
  expect(inputs?.map(({ id, distance }) => [id, distance])).toEqual([
    ["b", 1],
    ["c", 1],
    ["d", 2],
  ]);
});
