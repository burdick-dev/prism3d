import { afterEach, expect, spyOn, test } from "bun:test";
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
import { cleanupProjectsFixture, projectsFixture } from "../../../screen/__tests__/fixture";
import { element } from "../import-project";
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

test("an expired import offers the exact local return, but never local sign-in beneath Supervisor", async () => {
  const path = "/library/import?source=listing#download";
  const local = projectsFixture({ [`GET ${library}`]: { status: 401 } }, { path });
  const shown = local.mount("projects-import-project", element);
  const link = await screen.findByRole("link", { name: "Sign in" });
  expect(new URL(link.getAttribute("href") ?? "", location.origin).searchParams.get("next")).toBe(path);
  shown.remove();
  const ingressPath = "/api/hassio_ingress/fixture";
  const ingress = projectsFixture({ [`GET ${ingressPath}${library}`]: { status: 401 } }, { path, ingressPath });
  ingress.mount("projects-import-project", element);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("sign_in");
  expect(screen.queryByRole("link", { name: "Sign in" })).toBeNull();
  expect(screen.queryByLabelText("Choose files")).toBeNull();
});

test("import without configured storage offers setup but no device or Inbox chooser", async () => {
  const ingressPath = "/api/hassio_ingress/fixture";
  const api = projectsFixture(
    { [`GET ${ingressPath}${library}`]: { body: { storage_configured: false, projects: [] } } },
    { ingressPath },
  );
  api.mount("projects-import-project", element);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("no_storage_location");
  expect(screen.getByRole("link", { name: "Set up Library" }).getAttribute("href")).toBe(
    `${ingressPath}/help/projects/storage-locations`,
  );
  expect(screen.queryByLabelText("Choose files")).toBeNull();
});

test("removing the initial file reassigns the review to a remaining original, then clearing it returns to the chooser", async () => {
  const api = open();
  await start(file("Clip.step"), file("Clip.stl"));
  const first = row("Clip.step").getByRole("button", { name: "Remove" });
  fireEvent.click(first);
  await waitFor(() => expect(screen.queryByRole("group", { name: "Clip.step" }) === null).toBe(true));
  expect(screen.queryByRole("combobox", { name: "Initial file" })).toBeNull();
  fireEvent.click(row("Clip.stl").getByRole("button", { name: "Remove" }));
  await screen.findByLabelText("Choose files");
  expect(screen.queryByRole("form", { name: "Review import" })).toBeNull();
  expect(api.sent("POST", grouped)).toEqual([]);
});

test("an empty drop refuses links locally while keeping the file chooser enabled", async () => {
  open();
  const zone = await screen.findByRole("group", { name: "Design files" });
  fireEvent.dragEnter(zone);
  await waitFor(() => expect(zone.getAttribute("data-over")).toBe("true"));
  fireEvent.dragLeave(zone);
  await waitFor(() => expect(zone.getAttribute("data-over")).toBe("false"));
  fireEvent.drop(zone, { dataTransfer: { files: [], items: [] } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("no_files");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Choose files" }).disabled).toBe(false);
});

test("the device drop area and the keyboard-accessible button open the same native picker only once each", async () => {
  open();
  const field = await screen.findByLabelText<HTMLInputElement>("Choose files");
  const picker = spyOn(field, "click");
  try {
    fireEvent.click(screen.getByRole("button", { name: "Choose files" }));
    expect(picker).toHaveBeenCalledTimes(1);
    const zone = within(screen.getByRole("group", { name: "Design files" }));
    fireEvent.click(zone.getByText("Drop files here"));
    expect(picker).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("form", { name: "Review import" })).toBeNull();
  } finally {
    picker.mockRestore();
  }
});

test("a definite grouped-import refusal allows refreshing the chosen destination without uploading again", async () => {
  const api = open({ [`POST ${grouped}`]: { status: 422 } });
  await start(file("clip.stl"));
  await screen.findByRole("combobox", { name: "Save to" });
  selectValue("Save to", archive.id);
  const submit = save();
  await waitFor(() => expect(submit.disabled).toBe(false));
  fireEvent.click(save());
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("rejected");
  fireEvent.click(screen.getByRole("button", { name: "Refresh locations" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Refresh locations" }) === null).toBe(true));
  expect(api.sent("POST", grouped)).toHaveLength(1);
  expect(screen.getByRole("form", { name: "Review import" })).toBeInstanceOf(HTMLFormElement);
});
