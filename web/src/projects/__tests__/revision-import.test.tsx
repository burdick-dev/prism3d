import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { importScopeHeader } from "../data/upload";
import { history, mesh, project } from "./directory-fixtures";
import { archive, storagePath, workshop } from "./fixtures";

const library = "/api/projects/library";
const start = `${library}/from-revision`;

test("a copied revision links to its visible source and retains source credit independently of access", async () => {
  const attribution = {
    user: {},
    embedded: {},
    method: "revision",
    acquired_at: mesh.saved_at,
    source_credits: [
      {
        method: "device",
        acquired_at: mesh.saved_at,
        user: { creator: "Original author" },
        embedded: { license: "CC BY" },
      },
    ],
  };
  const source_revision = { project_id: "earlier", revision_id: "original" };
  const copy = { ...mesh, origin: "revision", source_revision, attribution };
  const api = fakeApi({
    [`GET ${library}/bracket`]: { body: project },
    [`GET ${library}/bracket/files`]: { body: { ...history, files: [{ ...history.files[1], revisions: [copy] }] } },
  });
  window.history.replaceState(null, "", "/projects/library/bracket");
  render(<ProjectsApp />);
  const link = await screen.findByRole("link", { name: "View source revision" });
  expect(link.getAttribute("href")).toBe("/library/earlier#revision-original");
  expect(screen.getByText("Original author")).toBeTruthy();
  expect(screen.getByText("CC BY")).toBeTruthy();
  expect(api.sent("GET", `${library}/earlier`)).toHaveLength(0);
});
const destination = {
  ...project,
  id: "dest",
  title: "Second",
  location_id: archive.id,
  location_name: archive.name,
  location_revision: "b",
};
const previous = { ...mesh, id: "prior", file_name: "older.obj", size: 5, sha256: "a".repeat(64) };
const files = { ...history, generation: 5, files: [{ ...history.files[1], revisions: [previous, mesh] }] };
const source = {
  project_id: project.id,
  location_revision: project.location_revision,
  generation: 5,
  revision_id: previous.id,
};

async function open() {
  const api = fakeApi({
    [`GET ${library}`]: {
      headers: { [importScopeHeader]: "writer" },
      body: { storage_configured: true, projects: [project, destination] },
    },
    [`GET ${storagePath}`]: { body: { locations: [workshop, archive] } },
    [`GET ${library}/bracket`]: { body: project },
    [`GET ${library}/bracket/files`]: { body: files },
    [`GET ${library}/dest`]: { body: destination },
    [`GET ${library}/dest/files`]: { body: { ...history, generation: 9 } },
    [`POST ${start}`]: { status: 409, body: { error: "Project changed." } },
  });
  window.history.replaceState(null, "", "/projects/library/import");
  render(<ProjectsApp standalone />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "From a saved revision" }));
  return { api, user };
}

const save = () => screen.getByRole<HTMLButtonElement>("button", { name: "Save to Library" });

test("neither destination accepts a blank name for an otherwise complete copy", async () => {
  const { api, user } = await open();
  await user.selectOptions(screen.getByLabelText("Source project"), project.id);
  await user.selectOptions(await screen.findByLabelText("Saved revision"), previous.id);
  await user.type(screen.getByLabelText("Project name"), "   ");
  expect(save().disabled).toBe(true);
  await user.selectOptions(screen.getByLabelText("Start as"), "New model");
  await user.selectOptions(screen.getByLabelText("Destination project"), project.id);
  expect(save().disabled).toBe(true);
  expect(api.sent("POST", start)).toHaveLength(0);
});

test("a new project from an older save sends only exact revision and destination IDs", async () => {
  const { api, user } = await open();
  await user.selectOptions(screen.getByLabelText("Source project"), "bracket");
  await user.selectOptions(await screen.findByLabelText("Saved revision"), previous.id);
  await user.selectOptions(await screen.findByLabelText("Save to"), archive.id);
  await user.type(screen.getByLabelText("Project name"), "Variant");
  expect(api.sent("POST", start)).toHaveLength(0);
  await user.click(save());
  await screen.findByText("Project changed.");
  const [request] = firstItems(api.sent("POST", start), 1);
  expect(request.body).toEqual({
    import_id: expect.any(String),
    source,
    location_id: archive.id,
    destination: { type: "new", title: "Variant" },
  });
  expect(request.headers.get(importScopeHeader)).toBe("writer");
  expect(request.headers.get("X-Prism3D-Upload")).toBe("1");
  expect(api.sent("POST", `${library}/grouped`)).toHaveLength(0);
  expect(api.sent("GET", `${library}/bracket/revisions/prior/original`)).toHaveLength(0);
  api.route(`GET ${library}/bracket/files`, { body: { ...files, generation: 6 } });
  await user.click(screen.getByRole("button", { name: "Refresh selection" }));
  const choice = await screen.findByLabelText<HTMLSelectElement>("Save to");
  expect(choice.value).toBe("");
  expect(save().disabled).toBe(true);
  await user.selectOptions(choice, workshop.id);
  await user.click(save());
  await waitFor(() => expect(api.sent("POST", start)).toHaveLength(2));
  expect(nth(api.sent("POST", start), 1).body).toMatchObject({
    source: { ...source, generation: 6 },
    location_id: workshop.id,
  });
});

test("a new model in the source project shares one generation and pins a lost copy", async () => {
  const { api, user } = await open();
  await user.selectOptions(screen.getByLabelText("Source project"), project.id);
  await user.selectOptions(await screen.findByLabelText("Saved revision"), previous.id);
  await user.type(screen.getByLabelText("Project name"), "A".repeat(81));
  await user.selectOptions(screen.getByLabelText("Start as"), "New model");
  await user.selectOptions(screen.getByLabelText("Destination project"), project.id);
  expect(save().disabled).toBe(true);
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("name_too_long");
  await user.clear(screen.getByLabelText("Model name"));
  await user.type(screen.getByLabelText("Model name"), "Copy");
  api.route(`POST ${start}`, ({ body }) => {
    const { import_id: id } = body as { import_id: string };
    api.route(`GET ${library}/receipts/${id}`, { status: 404, headers: { [importScopeHeader]: "writer" } });
    return { status: 201, body: { project_id: project.id, entries: [{ id, file_id: "f", revision_id: "r" }] } };
  });
  await user.click(save());
  const retry = await screen.findByRole("button", { name: "Retry import" });
  expect(api.sent("GET", `${library}/bracket/files`)).toHaveLength(1);
  expect(nth(api.sent("POST", start), 0).body).toMatchObject({
    source,
    destination: { type: "new_model", project_id: project.id, generation: 5 },
  });
  await user.click(retry);
  await waitFor(() => expect(api.sent("POST", start)).toHaveLength(2));
  expect(nth(api.sent("POST", start), 1).body).toEqual(nth(api.sent("POST", start), 0).body);
  expect(api.sent("POST", `${library}/grouped`)).toHaveLength(0);
});

test("refreshing a rejected model copy checks both projects before any resubmission", async () => {
  const { api, user } = await open();
  await user.selectOptions(screen.getByLabelText("Source project"), project.id);
  await user.selectOptions(await screen.findByLabelText("Saved revision"), previous.id);
  await user.selectOptions(screen.getByLabelText("Start as"), "New model");
  await user.selectOptions(screen.getByLabelText("Destination project"), destination.id);
  await user.type(screen.getByLabelText("Model name"), "Variant");
  await screen.findByText(archive.name);
  await user.click(save());
  await user.click(await screen.findByRole("button", { name: "Refresh selection" }));
  await waitFor(() => expect(api.sent("GET", `${library}/dest/files`)).toHaveLength(2));
  expect(api.sent("GET", `${library}/bracket/files`)).toHaveLength(2);
  expect(api.sent("POST", start)).toHaveLength(1);
});

test("a new model uses the existing project's storage and recovers the exact copy", async () => {
  const { api, user } = await open();
  await user.selectOptions(screen.getByLabelText("Source project"), "bracket");
  await user.selectOptions(await screen.findByLabelText("Saved revision"), previous.id);
  await user.selectOptions(screen.getByLabelText("Start as"), "New model");
  await user.selectOptions(screen.getByLabelText("Destination project"), destination.id);
  await user.type(screen.getByLabelText("Model name"), "Variant");
  await screen.findByText(archive.name);
  api.route(`POST ${start}`, ({ body }) => {
    const { import_id: id } = body as { import_id: string };
    api.route(`GET ${library}/receipts/${id}`, {
      body: { project_id: "dest", entries: [{ id, model_id: "model", file_id: "file", revision_id: "new" }] },
    });
    return { status: 502 };
  });
  await user.click(save());
  await waitFor(() => expect(window.location.pathname).toBe("/library/dest"));
  expect(api.sent("POST", start)).toHaveLength(1);
  expect(nth(api.sent("POST", start), 0).body).toMatchObject({
    source,
    location_id: archive.id,
    destination: { type: "new_model", project_id: "dest", name: "Variant", location_revision: "b", generation: 9 },
  });
});

test("legacy revisions without originals are not silently rebuilt; changing source clears the choice", async () => {
  const { api, user } = await open();
  api.route(`GET ${library}/dest/files`, {
    body: { ...files, files: [{ ...files.files[0], revisions: [{ ...previous, size: null, sha256: null }] }] },
  });
  await user.selectOptions(screen.getByLabelText("Source project"), "bracket");
  await user.selectOptions(await screen.findByLabelText("Saved revision"), previous.id);
  await user.type(screen.getByLabelText("Project name"), "Variant");
  expect(save().disabled).toBe(false);
  await user.selectOptions(screen.getByLabelText("Source project"), destination.id);
  expect(save().disabled).toBe(true);
  const select = await screen.findByLabelText<HTMLSelectElement>("Saved revision");
  expect(select.value).toBe("");
  expect(within(select).getByRole<HTMLOptionElement>("option", { name: /no retained original/i }).disabled).toBe(true);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("heading", { name: "Add to Library" })).toBeTruthy();
  expect(api.sent("POST", start)).toHaveLength(0);
});
