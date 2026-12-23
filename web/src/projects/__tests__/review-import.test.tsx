import { expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { importScopeHeader } from "../data/upload";
import { archive, storagePath, workshop } from "./fixtures";

const apiPath = "/api/projects/library";
const grouped = `${apiPath}/grouped`;
const project = {
  id: "bracket",
  title: "Desk bracket",
  revision_id: "one",
  file_name: "Bracket.step",
  file_count: 1,
  location_id: archive.id,
  location_revision: "binding",
  location_name: archive.name,
  can_move: true,
  source_url: null,
  kind: "exchange",
};
const revision = { file_name: project.file_name, parent_revision_id: null, origin: "local_upload" };
const history = {
  generation: 3,
  models: [{ name: "Bracket", id: "clamp" }],
  files: [
    {
      id: "part",
      model_id: "clamp",
      file_name: project.file_name,
      kind: "exchange",
      revisions: [
        { ...revision, id: "one" },
        { ...revision, id: "two", parent_revision_id: "one" },
      ],
    },
  ],
};

function open(standalone = false) {
  const api = fakeApi({
    [`GET ${apiPath}`]: {
      body: { storage_configured: true, projects: [project], inboxes: ["Downloads"] },
      headers: { [importScopeHeader]: "writer" },
    },
    [`GET ${storagePath}`]: { body: { locations: [workshop, archive] } },
    [`GET ${apiPath}/bracket`]: { body: project },
    [`GET ${apiPath}/bracket/files`]: { body: history },
    [`POST ${grouped}`]: { status: 422, body: { error: "Check the selected files." } },
  });
  window.history.replaceState(null, "", "/projects/library/import");
  const user = userEvent.setup({ applyAccept: false });
  render(<ProjectsApp standalone={standalone} />);
  return { api, user };
}

function file(name: string) {
  return new File([name], name);
}

const row = (name: string) => within(screen.getByRole("group", { name }));
const save = () => screen.getByRole<HTMLButtonElement>("button", { name: "Save to Library" });
const choose = () => screen.findByLabelText("Choose files");

test("a device file needs no listing, declaration or transfer before the explicit save", async () => {
  const { api, user } = open(true);
  const step = file("Bracket.step");
  await user.upload(await choose(), step);
  await screen.findByRole("heading", { name: "Save to Library" });
  await screen.findByText(/Only you/);
  await user.selectOptions(await screen.findByLabelText("Save to"), archive.id);
  expect(api.sent("POST", grouped)).toHaveLength(0);
  await user.click(save());
  await screen.findByText("Check the selected files.");
  const [request] = firstItems(api.sent("POST", grouped), 1);
  const body = request.body as FormData;
  const plan = JSON.parse(String(body.get("plan")));
  expect(plan.location_id).toBe(archive.id);
  expect(plan.entries).toEqual([{ id: plan.destination.initial_entry_id, target: { type: "initial_model" } }]);
  expect((body.get(plan.entries[0].id) as File).name).toBe(step.name);
  expect(request.headers.get(importScopeHeader)).toBe("writer");
  expect(api.sent("POST", apiPath)).toHaveLength(0);
  expect(save().disabled).toBe(false);
});

test("drop, correct the grouping and retain different credit on each file", async () => {
  const { api, user } = open();
  const files = ["Bracket.FCStd", "Bracket.step", "PLA.3mf"].map(file);
  const zone = await screen.findByRole("group", { name: "Design files" });
  fireEvent.drop(zone, { dataTransfer: { files, items: [] } });
  await screen.findByRole("heading", { name: "Save files to Library" });
  await user.type(screen.getByLabelText("Project name"), "Wall mount");
  const step = row("Bracket.step");
  await user.selectOptions(step.getByLabelText("Placement"), "Project files");
  await user.click(step.getByText("Edit details"));
  await user.type(step.getByLabelText("Creator"), "Ada");
  const profile = row("PLA.3mf");
  await user.click(profile.getByText("Edit details"));
  await user.type(profile.getByLabelText("Profile author"), "Bo");
  await user.type(profile.getByLabelText("License"), "Custom");
  await user.type(profile.getByLabelText("Original listing URL"), "file:///private");
  expect(save().disabled).toBe(true);
  await user.clear(profile.getByLabelText("Original listing URL"));
  await user.type(profile.getByLabelText("Original listing URL"), "https://example.org/clip");
  expect(api.sent("POST", grouped)).toHaveLength(0);
  await user.click(save());
  await screen.findByText("Check the selected files.");
  const body = nth(api.sent("POST", grouped), 0).body as FormData;
  const { destination, entries } = JSON.parse(String(body.get("plan")));
  expect(destination).toEqual({ type: "new", title: "Wall mount", initial_entry_id: entries[0].id });
  expect(entries[1].target).toEqual({ type: "project" });
  expect(entries[1].attribution).toEqual({ creator: "Ada" });
  expect(entries[2].attribution).toEqual({
    profile_author: "Bo",
    license: "Custom",
    source_url: "https://example.org/clip",
  });
  expect(entries[0].attribution).toBeUndefined();
});

test("an existing project uses its own location and an explicit compatible parent, never a name match", async () => {
  const { api, user } = open();
  await user.upload(await choose(), [file("Bracket.step"), file("Other.step")]);
  await user.selectOptions(await screen.findByLabelText("Project"), "Desk bracket");
  await screen.findByRole("option", { name: "New project" });
  const parent = "Update · Bracket · Bracket.step, revision 1";
  await row("Bracket.step").findByRole("option", { name: parent });
  await user.selectOptions(row("Bracket.step").getByLabelText("Placement"), parent);
  await user.selectOptions(
    row("Other.step").getByLabelText("Placement"),
    "Update · Bracket · Bracket.step, revision 2",
  );
  expect(save().disabled).toBe(true);
  await user.selectOptions(row("Other.step").getByLabelText("Placement"), "Model · Bracket");
  await user.click(save());
  await screen.findByText("Check the selected files.");
  const body = nth(api.sent("POST", grouped), 0).body as FormData;
  const plan = JSON.parse(String(body.get("plan")));
  expect(plan.location_id).toBe(archive.id);
  expect(plan.destination).toEqual({
    type: "existing",
    project_id: "bracket",
    location_revision: "binding",
    generation: 3,
  });
  expect(plan.entries[0].target).toEqual({ type: "revision", parent_revision_id: "one" });
  expect(plan.entries[1].target).toEqual({ type: "model", model_id: "clamp" });
});

test("losing write access after choosing files blocks that destination, not a new project", async () => {
  const { api, user } = open();
  api.route(`GET ${apiPath}/bracket`, { body: { ...project, can_move: false } });
  await user.upload(await choose(), file("new.step"));
  await user.selectOptions(await screen.findByLabelText("Project"), project.id);
  await screen.findByText(/Could not load this project’s files/);
  expect(save().disabled).toBe(true);
  await user.selectOptions(screen.getByLabelText("Project"), "New project");
  await screen.findByLabelText("Save to");
  expect(row("new.step").getByText(/Initial file/)).toBeTruthy();
  expect(save().disabled).toBe(false);
  expect(api.sent("POST", grouped)).toHaveLength(0);
});

test("refreshing after a move reviews the new storage binding before a second save", async () => {
  const { api, user } = open();
  api.route(`POST ${grouped}`, { status: 409, body: { error: "Destination changed." } });
  await user.upload(await choose(), file("Other.step"));
  await user.selectOptions(await screen.findByLabelText("Project"), project.id);
  await screen.findByLabelText("Placement");
  await user.click(save());
  await screen.findByText("Destination changed.");
  api.route(`GET ${apiPath}/bracket`, {
    body: { ...project, location_id: workshop.id, location_name: workshop.name, location_revision: "moved" },
  });
  api.route(`GET ${apiPath}/bracket/files`, { body: { ...history, generation: 5 } });
  await user.click(screen.getByRole("button", { name: "Refresh project" }));
  await screen.findByText(workshop.name);
  expect(api.sent("POST", grouped)).toHaveLength(1);
  await user.click(save());
  await waitFor(() => expect(api.sent("POST", grouped)).toHaveLength(2));
  const body = nth(api.sent("POST", grouped), 1).body as FormData;
  expect(JSON.parse(String(body.get("plan")))).toMatchObject({
    location_id: workshop.id,
    destination: { generation: 5, location_revision: "moved" },
  });
});

test("bad drops and partial downloads stay local and cancel saves nothing", async () => {
  const { api, user } = open();
  const zone = await screen.findByRole("group", { name: "Design files" });
  fireEvent.drop(zone, { dataTransfer: { files: [], items: [] } });
  expect(await screen.findByRole("alert")).toBeTruthy();
  await user.upload(await choose(), file("broken.3mf.part"));
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unfinished"));
  await user.upload(await choose(), file("model.stl"));
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(window.location.pathname).toBe("/library");
  expect(api.sent("POST", grouped)).toHaveLength(0);
});

test("a new initial file, duplicate names and removals keep edits attached to the right entry", async () => {
  const { api, user } = open();
  await user.upload(await choose(), [file("Clip.step"), file("Clip.stl"), file("Clip.3mf")]);
  await screen.findByLabelText("Initial file");
  expect(row("Clip.stl").getByRole<HTMLOptionElement>("option", { name: "First model" }).selected).toBe(true);
  await user.selectOptions(screen.getByLabelText("Initial file"), "Clip.stl");
  await user.upload(screen.getByLabelText("Add more files"), new File(["second"], "Clip.step"));
  await screen.findByText(/Duplicate names/);
  const second = row("Clip.step (file 4)");
  await user.click(second.getByText("Edit details"));
  await user.type(second.getByLabelText("Creator"), "Second");
  await user.click(row("Clip.step (file 1)").getByRole("button", { name: "Remove" }));
  await user.click(row("Clip.stl").getByRole("button", { name: "Remove" }));
  expect(row("Clip.step").getByDisplayValue("Second")).toBeTruthy();
  await user.click(save());
  await screen.findByText("Check the selected files.");
  const body = nth(api.sent("POST", grouped), 0).body as FormData;
  const { entries, destination } = JSON.parse(String(body.get("plan")));
  expect(entries).toHaveLength(2);
  expect(destination.initial_entry_id).toBe(entries[0].id);
  expect(entries[1].attribution).toEqual({ creator: "Second" });
  expect((body.get(entries[1].id) as File).size).toBe(6);
});

test("an Inbox selection is reviewed as a server copy and sends no local file", async () => {
  const { api, user } = open();
  api.route("GET /api/projects/inbox", {
    body: { files: [{ name: "hook.3mf", size: 80, version: "v2", modified_at: 1_700_000_000 }], truncated: false },
  });
  await user.click(await screen.findByRole("button", { name: "Choose from Inbox" }));
  await user.click(await screen.findByRole("button", { name: "Select hook.3mf" }));
  await screen.findByText(/already on the server in Downloads/);
  await screen.findByLabelText("Save to");
  expect(api.sent("POST", grouped)).toHaveLength(0);
  await user.click(save());
  await screen.findByText("Check the selected files.");
  const body = nth(api.sent("POST", grouped), 0).body as FormData;
  expect([...body.keys()]).toEqual(["plan"]);
  const plan = JSON.parse(String(body.get("plan")));
  expect(plan.entries[0].inbox).toEqual({ name: "Downloads", file_name: "hook.3mf", version: "v2" });
});

test("Save a link only goes directly to the private bookmark form without contacting a site", async () => {
  const { api, user } = open();
  api.route("GET /api/projects/designs", { body: { scope: "writer", revision: "1", items: [] } });
  await user.click(await screen.findByRole("link", { name: /Save a link only/ }));
  await user.type(await screen.findByLabelText("Title"), "Bracket");
  await user.type(screen.getByLabelText("Address"), "https://example.org/bracket");
  api.route("POST /api/projects/designs", { status: 422 });
  await user.click(screen.getByRole("button", { name: "Save link" }));
  await waitFor(() => expect(api.sent("POST", "/api/projects/designs")).toHaveLength(1));
  expect(api.sent("GET", "/bracket")).toHaveLength(0);
  expect(api.sent("POST", grouped)).toHaveLength(0);
});

test("cancelling a bookmark returns to the import chooser", async () => {
  const { api, user } = open();
  api.route("GET /api/projects/designs", { body: { scope: "writer", revision: "1", items: [] } });
  await user.click(await screen.findByRole("link", { name: /Save a link only/ }));
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  await screen.findByRole("heading", { name: "Add to Library" });
  expect(api.sent("POST", "/api/projects/designs")).toHaveLength(0);
});

test("typing a project name and pressing Enter does not transfer files", async () => {
  const { api, user } = open();
  await user.upload(await choose(), file("clip.stl"));
  await screen.findByLabelText("Save to");
  await user.type(screen.getByLabelText("Project name"), "Bench clip{Enter}");
  expect(api.sent("POST", grouped)).toHaveLength(0);
  expect(save().disabled).toBe(false);
});

test("a lost reply checks the receipt and only a confirmed miss enables explicit, identical retry", async () => {
  const { api, user } = open();
  let path = "";
  api.route(`POST ${grouped}`, ({ body }) => {
    const plan = JSON.parse(String((body as FormData).get("plan")));
    path = `${apiPath}/receipts/${plan.import_id}`;
    return { status: 502 };
  });
  await user.upload(await choose(), file("clip.stl"));
  await screen.findByLabelText("Save to");
  await user.click(save());
  await screen.findByRole("button", { name: "Check receipt" });
  expect(api.sent("GET", path)).toHaveLength(1);
  expect(screen.getByLabelText("Project name").closest("fieldset")?.disabled).toBe(true);
  api.route(`GET ${path}`, { status: 404, headers: { [importScopeHeader]: "writer" } });
  await user.click(screen.getByRole("button", { name: "Check receipt" }));
  const retry = await screen.findByRole("button", { name: "Retry import" });
  expect(api.sent("POST", grouped)).toHaveLength(1);
  api.route(`POST ${grouped}`, { status: 409, body: { error: "Project changed." } });
  await user.click(retry);
  await screen.findByText(/Project changed/);
  const [original, replay] = firstItems(api.sent("POST", grouped), 2);
  expect((original.body as FormData).get("plan")).toBe((replay.body as FormData).get("plan"));
  expect(screen.queryByRole("button", { name: "Save to Library" })).toBeNull();
});

test("a storage error with a scoped miss keeps the selection locked for an explicit retry", async () => {
  const { api, user } = open();
  api.route(`POST ${grouped}`, ({ body }) => {
    const plan = JSON.parse(String((body as FormData).get("plan")));
    api.route(`GET ${apiPath}/receipts/${plan.import_id}`, {
      status: 404,
      headers: { [importScopeHeader]: "writer" },
    });
    return { status: 503, body: { error: "Check temporary storage." } };
  });
  await user.upload(await choose(), file("clip.stl"));
  await screen.findByLabelText("Save to");
  await user.click(save());
  await screen.findByRole("button", { name: "Retry import" });
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unconfirmed");
  expect(screen.getByLabelText("Project name").closest("fieldset")?.disabled).toBe(true);
  expect(api.sent("POST", grouped)).toHaveLength(1);
});

test.each(["malformed", "lost"])(
  "a positive receipt after a %s response opens the project without resending",
  async (failure) => {
    const { api, user } = open();
    api.route(`POST ${grouped}`, ({ body }) => {
      const plan = JSON.parse(String((body as FormData).get("plan")));
      api.route(`GET ${apiPath}/receipts/${plan.import_id}`, {
        body: { project_id: "saved", entries: [{ id: plan.entries[0].id, file_id: "f", revision_id: "r" }] },
      });
      if (failure === "lost") throw new TypeError("The connection was interrupted");
      return { status: 201, body: { project_id: "wrong", entries: [] } };
    });
    await user.upload(await choose(), file("clip.stl"));
    await screen.findByLabelText("Save to");
    await user.click(save());
    await waitFor(() => expect(window.location.pathname).toBe("/library/saved"));
    expect(api.sent("POST", grouped)).toHaveLength(1);
  },
);

test("an oversized review plan keeps all files editable without sending a partial import", async () => {
  const { api, user } = open();
  const files = Array.from({ length: 16 }, (_, index) => file(`${index}.step`));
  await user.upload(await choose(), files);
  await screen.findByLabelText("Save to");
  for (const input of screen.getAllByLabelText("Creator")) {
    fireEvent.change(input, { target: { value: "x".repeat(4096) } });
  }
  await user.click(save());
  await screen.findByText(/Shorten the project name/);
  expect(api.sent("POST", grouped)).toHaveLength(0);
  expect(save().disabled).toBe(false);
});

test("an oversized addition keeps the existing review and allows a smaller selection", async () => {
  const { api, user } = open();
  await user.upload(await choose(), file("start.step"));
  await user.type(await screen.findByLabelText("Project name"), "Bracket");
  const add = screen.getByLabelText("Add more files");
  await user.upload(
    add,
    Array.from({ length: 32 }, (_, index) => file(`part-${index}.stl`)),
  );
  await screen.findByText(/Choose up to 32 files/);
  expect(screen.queryByText("part-0.stl")).toBeNull();
  await user.upload(add, file("other.stl"));
  await screen.findByText("other.stl", { selector: "strong" });
  expect(screen.getByLabelText<HTMLInputElement>("Project name").value).toBe("Bracket");
  expect(screen.queryByText(/Choose up to 32 files/)).toBeNull();
  expect(api.sent("POST", grouped)).toHaveLength(0);
});

test("reviewing a ZIP preserves paths, sends the original once and rejects a second ZIP", async () => {
  const { api, user } = open();
  // Python zipfile, writestr(ZipInfo("a/pin.step"), "0") and writestr(ZipInfo("b/pin.step"), "1").
  const bytes = Buffer.from(
    "UEsDBBQAAAAAAAAAIQAh39v0AQAAAAEAAAAKAAAAYS9waW4uc3RlcDBQSwMEFAAAAAAAAAAhALfv3IMBAAAAAQAAAAoAAABiL3Bpbi5zdGVw" +
      "MVBLAQIUAxQAAAAAAAAAIQAh39v0AQAAAAEAAAAKAAAAAAAAAAAAAACAAQAAAABhL3Bpbi5zdGVwUEsBAhQDFAAAAAAAAAAhALfv3IMBAAAA" +
      "AQAAAAoAAAAAAAAAAAAAAIABKQAAAGIvcGluLnN0ZXBQSwUGAAAAAAIAAgBwAAAAUgAAAAAA",
    "base64",
  );
  const zip = new File([Uint8Array.from(bytes)], "parts.zip");
  await user.upload(await choose(), zip);
  await screen.findByText(/Duplicate names/);
  await user.upload(screen.getByLabelText("Add more files"), zip);
  await screen.findByText(/Save one ZIP at a time/);
  await user.click(save());
  await screen.findByText("Check the selected files.");
  const body = nth(api.sent("POST", grouped), 0).body as FormData;
  expect([...body.keys()]).toEqual(["plan", "bundle"]);
  expect((body.get("bundle") as File).name).toBe("parts.zip");
  const { entries } = JSON.parse(String(body.get("plan")));
  expect(entries.map((item: { member: string }) => item.member)).toEqual(["a/pin.step", "b/pin.step"]);
  await user.click(row("a/pin.step").getByText("Remove ZIP"));
  expect(await choose()).toBeTruthy();
});

test("removing the last file starts a fresh selection and a folder is not a file", async () => {
  const { api, user } = open();
  const zone = await screen.findByRole("group", { name: "Design files" });
  fireEvent.drop(zone, {
    dataTransfer: { files: [file("folder")], items: [{ webkitGetAsEntry: () => ({ isDirectory: true }) }] },
  });
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("folder");
  await user.upload(await choose(), file("one.stl"));
  await user.click(await screen.findByRole("button", { name: "Remove" }));
  expect(await screen.findByRole("heading", { name: "Add to Library" })).toBeTruthy();
  expect(api.sent("POST", grouped)).toHaveLength(0);
});
