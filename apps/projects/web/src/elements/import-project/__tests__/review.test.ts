import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  archive,
  choose,
  file,
  grouped,
  library,
  multipart,
  plan,
  project,
  selectValue,
  storage,
  value,
} from "../../../intake/__tests__/fixtures";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import { open } from "./fixture";

afterEach(cleanupProjectsFixture);
const save = () => screen.getByRole<HTMLButtonElement>("button", { name: "Save to Library" });
const row = (name: string) => within(screen.getByRole("group", { name }));

async function start(...files: File[]) {
  await screen.findByLabelText("Choose files");
  choose("Choose files", ...files);
  await screen.findByRole("form", { name: "Review import" });
}

test("a device file starts local review, then saves explicitly to the selected location without a listing", async () => {
  const api = open({ [`POST ${grouped}`]: { status: 422, body: { code: "invalid_file" } } });
  await start(file("clip.step"));
  await screen.findByRole("combobox", { name: "Save to" });
  selectValue("Save to", archive.id);
  await waitFor(() => expect(screen.getByRole<HTMLOptionElement>("option", { name: "Archive" }).selected).toBe(true));
  fireEvent.submit(screen.getByRole("form", { name: "Review import" }));
  expect(api.sent("POST", grouped)).toEqual([]);
  fireEvent.click(save());
  await screen.findByRole("alert");
  const [request] = api.sent("POST", grouped);
  const sent = plan(request);
  const [entry] = sent.entries;
  expect(sent.location_id).toBe(archive.id);
  expect(entry).toEqual({ id: expect.any(String), target: { type: "initial_model" } });
  const input = multipart(request).get(entry?.id ?? "");
  expect(input instanceof File && input.name).toBe("clip.step");
});

test("each entry keeps its own corrections and invalid listing blocks transfer until corrected", async () => {
  const api = open({ [`POST ${grouped}`]: { status: 422, body: { code: "invalid_file" } } });
  await screen.findByRole("group", { name: "Design files" });
  fireEvent.drop(screen.getByRole("group", { name: "Design files" }), {
    dataTransfer: { files: [file("Clip.step"), file("Clip.stl"), file("PLA.3mf")], items: [] },
  });
  await screen.findByRole("combobox", { name: "Save to" });
  value("Project name", "Wall mount");
  await waitFor(() => expect(screen.getByDisplayValue("Wall mount")).toBe(screen.getByLabelText("Project name")));
  fireEvent.change(row("Clip.stl").getByLabelText("Placement"), { target: { value: "project" } });
  await waitFor(() =>
    expect(row("Clip.stl").getByRole<HTMLOptionElement>("option", { name: "Project files" }).selected).toBe(true),
  );
  fireEvent.input(row("Clip.stl").getByLabelText("Creator"), { target: { value: "Ada" } });
  await waitFor(() => expect(row("Clip.stl").getByDisplayValue("Ada")).toBe(row("Clip.stl").getByLabelText("Creator")));
  fireEvent.input(row("PLA.3mf").getByLabelText("Profile author"), { target: { value: "Bo" } });
  await waitFor(() =>
    expect(row("PLA.3mf").getByDisplayValue("Bo")).toBe(row("PLA.3mf").getByLabelText("Profile author")),
  );
  fireEvent.input(row("PLA.3mf").getByLabelText("Original listing URL"), { target: { value: "file:///private" } });
  await waitFor(() => expect(save().disabled).toBe(true));
  fireEvent.input(row("PLA.3mf").getByLabelText("Original listing URL"), {
    target: { value: "https://example.org/clip" },
  });
  await waitFor(() => expect(save().disabled).toBe(false));
  fireEvent.click(save());
  await screen.findByRole("alert");
  const { destination, entries } = plan(api.sent("POST", grouped)[0]);
  expect(destination).toEqual({ type: "new", initial_entry_id: entries[0]?.id, title: "Wall mount" });
  expect(entries[1]).toMatchObject({ target: { type: "project" }, attribution: { creator: "Ada" } });
  expect(entries[2]?.attribution).toEqual({ profile_author: "Bo", source_url: "https://example.org/clip" });
});

test("existing projects use their own binding and allow only one explicit update per logical file", async () => {
  const api = open({ [`POST ${grouped}`]: { status: 422 } });
  await start(file("new.3mf"), file("other.3mf"));
  selectValue("Project", project.id);
  await waitFor(() =>
    expect(
      row("new.3mf").getByRole("option", { name: "Update · Bracket · clip.3mf, revision 1" }).getAttribute("value"),
    ).toBe("revision:first"),
  );
  fireEvent.change(row("new.3mf").getByLabelText("Placement"), { target: { value: "revision:first" } });
  await waitFor(() =>
    expect(
      row("new.3mf").getByRole<HTMLOptionElement>("option", { name: "Update · Bracket · clip.3mf, revision 1" })
        .selected,
    ).toBe(true),
  );
  fireEvent.change(row("other.3mf").getByLabelText("Placement"), { target: { value: "revision:alternate" } });
  await waitFor(() => expect(save().disabled).toBe(true));
  fireEvent.change(row("other.3mf").getByLabelText("Placement"), { target: { value: "model:clamp" } });
  await waitFor(() => expect(save().disabled).toBe(false));
  fireEvent.click(save());
  await screen.findByRole("alert");
  const selection = plan(api.sent("POST", grouped)[0]);
  expect(selection.location_id).toBe(archive.id);
  expect(selection.destination).toEqual({
    type: "existing",
    project_id: project.id,
    location_revision: "binding",
    generation: 3,
  });
  expect(selection.entries.map(({ target }) => target)).toEqual([
    { type: "revision", parent_revision_id: "first" },
    { type: "model", model_id: "clamp" },
  ]);
});

test("lost write access does not turn the reviewed destination into a new project", async () => {
  const api = open({ [`GET ${library}/${project.id}`]: { body: { ...project, can_move: false } } });
  await start(file("clip.step"));
  selectValue("Project", project.id);
  await screen.findByRole("alert");
  expect(save().disabled).toBe(true);
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Project" }).value).toBe(project.id);
  expect(api.sent("POST", grouped)).toEqual([]);
  selectValue("Project", "");
  await waitFor(() => expect(save().disabled).toBe(false));
});

test("a folder and a partial download are refused in place", async () => {
  const api = open();
  fireEvent.drop(await screen.findByRole("group", { name: "Design files" }), {
    dataTransfer: { files: [file("folder")], items: [{ webkitGetAsEntry: () => ({ isDirectory: true }) }] },
  });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("folder");
  choose("Choose files", file("clip.3mf.part"));
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unfinished"));
  expect(window.location.pathname).toBe("/library/import");
  expect(api.sent("POST", grouped)).toEqual([]);
});

test("an unavailable location permits review but does not authorize another destination", async () => {
  const api = open({
    [`GET ${storage}`]: { body: { locations: [{ ...archive, available: false, is_default: true }] } },
  });
  await start(file("clip.step"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("none_available");
  expect(save().disabled).toBe(true);
  expect(api.sent("POST", grouped)).toEqual([]);
});
