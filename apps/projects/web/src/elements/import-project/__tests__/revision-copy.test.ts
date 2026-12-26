import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import {
  alternate,
  files,
  history,
  original,
  project,
  receiptEntry,
  savedRevision,
  selectValue,
  value,
} from "../../../intake/__tests__/fixtures";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import { open } from "./fixture";

afterEach(cleanupProjectsFixture);

async function startCopy() {
  fireEvent.click(await screen.findByRole("button", { name: "From a saved revision" }));
  await screen.findByRole("combobox", { name: "Source project" });
  selectValue("Source project", project.id);
  await screen.findByRole("combobox", { name: "Saved revision" });
}

test("a copy to a new model uses one reviewed generation even when the same project is also the source", async () => {
  const api = open({
    [`POST ${savedRevision}`]: ({ body }) => {
      if (!body || typeof body !== "object" || !("import_id" in body) || typeof body.import_id !== "string")
        return { status: 422 };
      return {
        status: 201,
        body: { project_id: project.id, entries: [{ ...receiptEntry(body.import_id), model_id: "new-model" }] },
      };
    },
  });
  await startCopy();
  selectValue("Saved revision", original.id);
  selectValue("Start as", "model");
  await screen.findByRole("combobox", { name: "Destination project" });
  selectValue("Destination project", project.id);
  value("Model name", "Variant");
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save to Library" });
  await waitFor(() => expect(save.disabled).toBe(false));
  fireEvent.click(save);
  await waitFor(() => expect(window.location.pathname).toBe("/library/bracket"));
  const binding = { project_id: project.id, generation: 3, location_revision: "binding" };
  expect(api.sent("POST", savedRevision)[0]?.body).toEqual({
    import_id: expect.any(String),
    source: { ...binding, revision_id: original.id },
    location_id: project.location_id,
    destination: { type: "new_model", ...binding, name: "Variant" },
  });
});

test("a legacy revision without a retained original cannot be selected to start a copy", async () => {
  const api = open({
    [`GET ${files}`]: {
      body: {
        ...history,
        files: history.files.map((file) => ({
          ...file,
          revisions: file.revisions.map((revision) =>
            revision.id === alternate.id ? { ...revision, size: null, sha256: null } : revision,
          ),
        })),
      },
    },
  });
  await startCopy();
  expect(
    screen.getByRole<HTMLOptionElement>("option", { name: "Bracket · clip.3mf, revision 2 · No retained original" })
      .disabled,
  ).toBe(true);
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save to Library" });
  expect(save.disabled).toBe(true);
  expect(api.sent("POST", savedRevision)).toEqual([]);
});

test("cancelling a revision copy restores the device chooser and focuses its invoking control", async () => {
  const api = open();
  await startCopy();
  selectValue("Saved revision", original.id);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await screen.findByLabelText("Choose files");
  await waitFor(() =>
    expect(document.activeElement).toBe(
      screen.getByRole("button", {
        name: "From a saved revision",
        description: "Start a project or a new model from a file already in Library.",
      }),
    ),
  );
  expect(api.sent("POST", savedRevision)).toEqual([]);
});
