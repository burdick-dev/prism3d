import { afterEach, beforeEach, describe, expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, fireEvent, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import {
  archive,
  emptyPage,
  knownSaveId,
  offline,
  oneLocation,
  searchPath,
  settings,
  settingsPath,
  storagePath,
  tavily,
  withMakerWorld,
  withSaveIdEntropy,
  workshop,
} from "./fixtures";

const libraryApi = "/api/projects/library";
const libraryPath = "/library";
const importPath = "/library/import";
const listingPath = `${importPath}?source=listing`;
const projectPath = "/library/proj-1";
const project = {
  id: "proj-1",
  title: "Desk bracket",
  source_url: "https://models.example/listings/printable-42",
  creator: "Ada Workshop",
  license: "CC BY-SA",
  file_name: "desk-bracket.3mf",
  revision_id: "rev-1",
  location_id: workshop.id,
  location_revision: "7cd7d534-31bb-4d47-817b-e16996fcc4bc",
  location_name: workshop.name,
  can_move: false,
};
const empty = { storage_configured: true, projects: [] };
const richProject = {
  ...project,
  source_url: "https://makerworld.com/en/models/42",
  details: {
    description: "First line\n  Indented line\n\n<b>Plain text only</b>",
    profile_title: "Two-plate profile",
    file_size: 44_800_000,
    plate_count: 2,
    has_cover: true,
  },
  discovery: {
    title: "Title from Discover",
    snippet: "Excerpt from Discover",
    thumbnail_url: "https://imgs.search.brave.com/model-cover",
  },
};

function openPage(path: string, options?: Parameters<typeof userEvent.setup>[0]) {
  window.history.replaceState(null, "", path);
  const user = userEvent.setup(options);
  render(<ProjectsApp />);
  return user;
}

function projectNav() {
  return within(screen.getByRole("navigation", { name: "Library" }));
}

test("empty Library offers a local import, with Library active on both routes", async () => {
  const api = fakeApi({ ...oneLocation, [`GET ${libraryApi}`]: { body: empty } });
  const user = openPage(libraryPath);
  expect(await screen.findByRole("heading", { name: "No saved projects yet" })).toBeTruthy();
  const entry = screen.getByRole("link", { name: "Add to Library" });
  expect(entry.getAttribute("href")).toBe(importPath);
  expect(api.sent("GET", storagePath)).toHaveLength(0);
  await user.click(entry);
  expect(window.location.pathname).toBe(importPath);
  const heading = await screen.findByRole("heading", { name: "Add to Library" });
  expect(document.activeElement).toBe(heading);
  expect(projectNav().getByRole("link", { name: "Projects", current: "page" })).toBeTruthy();
  expect(projectNav().getByRole("link", { name: "Discover" }).getAttribute("href")).toBe("/library/discover");
  expect(api.sent("GET", settingsPath)).toHaveLength(0);
  expect(api.sent("GET", storagePath)).toHaveLength(0);
  expect(screen.queryByRole("combobox", { name: "Save to" })).toBeNull();
  await user.click(await screen.findByRole("button", { name: "Back to Library" }));
  expect(window.location.pathname).toBe(libraryPath);
  expect(document.activeElement).toBe(screen.getByRole("link", { name: "Add to Library" }));
  expect(api.sent("POST", libraryApi)).toHaveLength(0);
});

test("Discover offers import even when web search is not configured", async () => {
  fakeApi({
    ...oneLocation,
    [`GET ${libraryApi}`]: { body: empty },
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [tavily] } },
  });
  const user = openPage("/projects/");
  expect(await screen.findByRole("heading", { name: "Discover needs a search provider" })).toBeTruthy();
  await user.click(await screen.findByRole("link", { name: "Import 3MF" }));
  expect(window.location.pathname).toBe(importPath);
  expect(await screen.findByLabelText("3MF file")).toBeTruthy();
});

test("Discover still searches when object storage is not configured", async () => {
  fakeApi({
    [`GET ${libraryApi}`]: { body: { ...empty, storage_configured: false } },
    [`GET ${settingsPath}`]: { body: settings },
    "POST /api/projects/discover/search": { body: emptyPage },
  });
  const user = openPage("/projects/");
  await user.type(await screen.findByRole("searchbox"), "bracket{Enter}");
  expect(await screen.findByRole("heading", { name: "No results found" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Import 3MF" })).toBeNull();
});

test("Library keeps saved metadata visible without object storage and explains how to enable imports", async () => {
  fakeApi({ [`GET ${libraryApi}`]: { body: { storage_configured: false, projects: [project] } } });
  openPage(libraryPath);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("no_storage_location");
  expect(screen.getByRole("link", { name: "Set up Library" }).getAttribute("href")).toBe(
    "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/projects-library.md",
  );
  expect(await screen.findByRole("link", { name: "Desk bracket" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Add to Library" })).toBeNull();
  expect(screen.queryByRole("img")).toBeNull();
});

test("a direct import address explains unavailable storage instead of accepting a file", async () => {
  fakeApi({ [`GET ${libraryApi}`]: { body: { ...empty, storage_configured: false } } });
  const user = openPage(importPath);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("no_storage_location");
  expect(screen.queryByLabelText("Choose files")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(window.location.pathname).toBe(libraryPath);
  expect(await screen.findByRole("heading", { name: "No saved projects yet" })).toBeTruthy();
});

test("a failed Library read can be retried and is not shown as an empty Library", async () => {
  const api = fakeApi({ [`GET ${libraryApi}`]: { status: 503 } });
  const user = openPage(libraryPath);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(screen.queryByRole("heading", { name: "No saved projects yet" })).toBeNull();
  api.route(`GET ${libraryApi}`, { body: empty });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("heading", { name: "No saved projects yet" })).toBeTruthy();
});

test("a failed Library refresh keeps the last saved projects visible", async () => {
  const api = fakeApi({
    [`GET ${libraryApi}`]: { body: { ...empty, projects: [project] } },
    [`GET ${libraryApi}/proj-1`]: { body: project },
  });
  const user = openPage(libraryPath);
  await user.click(await screen.findByRole("link", { name: project.title }));
  api.route(`GET ${libraryApi}`, { status: 503 });
  await user.click(await screen.findByRole("link", { name: "Back to Library" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  expect(screen.getByRole("link", { name: project.title })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Add to Library" })).toBeTruthy();
});

test("Library searches title, creator, license and source across saved projects", async () => {
  fakeApi({
    [`GET ${libraryApi}`]: {
      body: {
        storage_configured: true,
        projects: [
          project,
          {
            ...project,
            id: "proj-2",
            title: "Cable clip",
            creator: null,
            license: null,
            source_url: "https://clip.test/",
          },
        ],
      },
    },
  });
  const user = openPage(libraryPath);
  const input = await screen.findByRole("searchbox", { name: "Search projects" });
  for (const query of ["DESK", "ada workshop", "cc by-sa", "printable-42"]) {
    await user.clear(input);
    await user.type(input, query);
    expect(screen.getByRole("link", { name: "Desk bracket" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Cable clip" })).toBeNull();
  }
  await user.clear(input);
  await user.type(input, "no such project");
  expect(screen.getByRole("heading", { name: "No matching projects" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Clear search" }));
  expect(document.activeElement).toBe(input);
  expect(screen.getByRole("link", { name: "Cable clip" })).toBeTruthy();
});

test("a saved project link navigates to detail and browser Back and Forward restore the route", async () => {
  fakeApi({
    [`GET ${libraryApi}`]: { body: { storage_configured: true, projects: [project] } },
    [`GET ${libraryApi}/proj-1`]: { body: project },
  });
  const user = openPage(libraryPath);
  await user.type(await screen.findByRole("searchbox", { name: "Search projects" }), "brack");
  await user.click(await screen.findByRole("link", { name: "Desk bracket" }));
  expect(window.location.pathname).toBe(projectPath);
  expect(document.activeElement).toBe(await screen.findByRole("heading", { name: "Desk bracket" }));
  act(() => window.history.back());
  await waitFor(() => expect(window.location.pathname).toBe(libraryPath));
  expect((await screen.findByRole<HTMLInputElement>("searchbox", { name: "Search projects" })).value).toBe("brack");
  expect(document.activeElement).toBe(screen.getByRole("link", { name: "Desk bracket" }));
  act(() => window.history.forward());
  await waitFor(() => expect(window.location.pathname).toBe(projectPath));
  expect(await screen.findByRole("heading", { name: "Desk bracket" })).toBeTruthy();
});

test("a direct project address shows its saved file, revision download, and attribution", async () => {
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: project } });
  openPage(`${projectPath}/`);
  expect(await screen.findByRole("heading", { name: "Desk bracket" })).toBeTruthy();
  expect(projectNav().getByRole("link", { name: "Projects", current: "page" })).toBeTruthy();
  expect(screen.queryByRole("navigation", { name: "Main" })).toBeNull();
  expect(screen.getByText("desk-bracket.3mf")).toBeTruthy();
  const files = within(screen.getByRole("region", { name: "Files" }));
  expect(files.getByText("Revision 1", { exact: false })).toBeTruthy();
  expect(files.getByRole("link", { name: "Download 3MF", description: /rebuilt/i }).getAttribute("href")).toBe(
    "/api/projects/library/proj-1/revisions/rev-1/download",
  );
  expect(files.queryByRole("link", { name: "Download original" })).toBeNull();
  expect(files.queryByText(/SHA-256|exact copy/i)).toBeNull();
  expect(screen.getByText("by Ada Workshop")).toBeTruthy();
  expect(screen.getByText("CC BY-SA")).toBeTruthy();
  expect(screen.getByText(workshop.name)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Move project" })).toBeNull();
  expect(screen.getByRole("link", { name: "View on models.example" }).getAttribute("href")).toBe(project.source_url);
  expect(screen.queryByRole("region", { name: "About this project" })).toBeNull();
  expect(files.queryByText(/plates|MB/)).toBeNull();
});

const originalFile = {
  file_name: "Bracket (PLA).3mf",
  size: 12_500_000,
  sha256: "63d9bc8147b22b1f4b341d8c4b67a57290abdf815ed42a4752f3844d135c5e8f",
};

test("Files distinguishes the exact import from the rebuilt revision and links to each download", async () => {
  const saved = { ...richProject, id: "proj 2", revision_id: "rev/2", original: originalFile };
  fakeApi({ [`GET ${libraryApi}/proj%202`]: { body: saved } });
  openPage(`${libraryPath}/proj%202`);
  const files = within(await screen.findByRole("region", { name: "Files" }));
  const original = files.getByRole("link", {
    name: "Download original",
    description: /exact copy.*Bracket \(PLA\)\.3mf.*12\.5 MB/i,
  });
  expect(original.getAttribute("href")).toBe("/api/projects/library/proj%202/revisions/rev%2F2/original");
  expect(original.hasAttribute("download")).toBe(true);
  expect(files.getByText(originalFile.file_name, { exact: false })).toBeTruthy();
  expect(files.getByText(/12\.5 MB/)).toBeTruthy();
  const rebuilt = files.getByRole("link", { name: "Download 3MF", description: /rebuilt/i });
  expect(rebuilt.getAttribute("href")).toBe("/api/projects/library/proj%202/revisions/rev%2F2/download");
  expect(rebuilt.hasAttribute("download")).toBe(true);
});

test("the original SHA-256 can be inspected and copied before display details arrive", async () => {
  const saved = { ...project, file_name: originalFile.file_name, original: originalFile };
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: saved } });
  const user = openPage(projectPath);
  const files = within(await screen.findByRole("region", { name: "Files" }));
  expect(files.getByText(originalFile.file_name, { exact: false })).toBeTruthy();
  expect(files.getByRole("link", { name: "Download original", description: /imported 3MF.*12\.5 MB/i })).toBeTruthy();
  await user.click(files.getByText("SHA-256"));
  expect(files.getByText(originalFile.sha256)).toBeTruthy();
  await user.click(files.getByRole("button", { name: "Copy SHA-256" }));
  expect(await navigator.clipboard.readText()).toBe(originalFile.sha256);
  expect(files.getByRole("status").getAttribute("data-state")).toBe("copied");
});

test("move confirms the original and selected locations, retries failed verification and updates the cached project", async () => {
  const movePath = `${libraryApi}/proj-1/move`;
  const original = { ...richProject, can_move: true };
  const moved = {
    ...original,
    location_id: archive.id,
    location_name: archive.name,
    location_revision: "7615a9c2-b071-4156-80b7-524e6dac8153",
  };
  const api = fakeApi({
    [`GET ${libraryApi}/proj-1`]: { body: original },
    [`GET ${libraryApi}`]: { body: { ...empty, projects: [original] } },
    [`GET ${storagePath}`]: { body: { locations: [workshop, offline, archive] } },
    [`POST ${movePath}`]: { status: 503, body: { error: "Verification failed." } },
  });
  const user = openPage(libraryPath);
  await user.click(await screen.findByRole("link", { name: project.title }));
  expect(await screen.findByText(workshop.name)).toBeTruthy();
  expect(api.sent("GET", storagePath)).toHaveLength(0);
  await user.click(screen.getByRole("button", { name: "Move project" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Move project?" }));
  expect(dialog.getByText(project.title)).toBeTruthy();
  expect(dialog.getByText(workshop.name)).toBeTruthy();
  const to = await dialog.findByRole("combobox", { name: "To" });
  expect(dialog.queryByRole("option", { name: /Workshop Library/ })).toBeNull();
  expect(dialog.getByRole<HTMLOptionElement>("option", { name: /Offsite Storage/ }).disabled).toBe(true);
  const confirm = dialog.getByRole<HTMLButtonElement>("button", { name: "Move project" });
  expect(confirm.disabled).toBe(true);
  await user.selectOptions(to, archive.id);
  expect(api.sent("POST", movePath)).toHaveLength(0);
  await user.click(confirm);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("move_request_failed");
  expect(dialog.getByText(workshop.name)).toBeTruthy();
  const pending = Promise.withResolvers<{ body: typeof moved }>();
  api.route(`POST ${movePath}`, () => pending.promise);
  await user.click(dialog.getByRole("button", { name: "Retry move" }));
  expect((await dialog.findByRole<HTMLButtonElement>("button", { name: /Moving/ })).disabled).toBe(true);
  expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "To" }).disabled).toBe(true);
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true);
  expect(api.sent("POST", movePath).map(({ body }) => body)).toEqual([
    { source_id: workshop.id, location_id: archive.id, location_revision: original.location_revision },
    { source_id: workshop.id, location_id: archive.id, location_revision: original.location_revision },
  ]);
  expect(nth(api.sent("POST", movePath), 0).headers.get("Content-Type")).toBe("application/json");
  await act(async () => pending.resolve({ body: moved }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await screen.findByText(archive.name)).toBeTruthy();
  expect(window.location.pathname).toBe(projectPath);
  api.route(`GET ${libraryApi}`, {
    body: { ...empty, projects: [moved, { ...project, id: "new", title: "New bracket" }] },
  });
  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  expect(await screen.findByRole("link", { name: "New bracket" })).toBeTruthy();
  await user.click(screen.getByRole("link", { name: project.title }));
  expect(await screen.findByText(archive.name)).toBeTruthy();

  api.route(`POST ${movePath}`, { body: { ...original, location_revision: "16a9092b-c35c-4656-b21e-25c6d895f113" } });
  await user.click(screen.getByRole("button", { name: "Move project" }));
  const back = within(await screen.findByRole("dialog"));
  await user.selectOptions(await back.findByRole("combobox", { name: "To" }), workshop.id);
  await user.click(back.getByRole("button", { name: "Move project" }));
  expect(nth(api.sent("POST", movePath), 2).body).toEqual({
    source_id: archive.id,
    location_id: workshop.id,
    location_revision: moved.location_revision,
  });
  expect(await screen.findByText(workshop.name)).toBeTruthy();
});

test("a move with no available target can refresh the choices or cancel without changing storage", async () => {
  const api = fakeApi({
    [`GET ${libraryApi}/proj-1`]: { body: { ...project, can_move: true } },
    ...oneLocation,
  });
  const user = openPage(projectPath);
  await user.click(await screen.findByRole("button", { name: "Move project" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("no_location");
  expect(dialog.queryByRole("combobox")).toBeNull();
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Move project" }).disabled).toBe(true);
  api.route(`GET ${storagePath}`, { body: { locations: [workshop, archive] } });
  await user.click(dialog.getByRole("button", { name: "Try again" }));
  await user.selectOptions(await dialog.findByRole("combobox", { name: "To" }), archive.id);
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByText(workshop.name)).toBeTruthy();
  expect(api.sent("POST", `${libraryApi}/proj-1/move`)).toHaveLength(0);
});

test("retrying a failed location read does not choose a move target, even if it is the default", async () => {
  const api = fakeApi({
    [`GET ${libraryApi}/proj-1`]: { body: { ...project, can_move: true } },
    [`GET ${storagePath}`]: { status: 503 },
  });
  const user = openPage(projectPath);
  await user.click(await screen.findByRole("button", { name: "Move project" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  const confirm = dialog.getByRole<HTMLButtonElement>("button", { name: "Move project" });
  expect(confirm.disabled).toBe(true);

  api.route(`GET ${storagePath}`, {
    body: {
      locations: [
        { ...workshop, is_default: false },
        { ...archive, is_default: true },
      ],
    },
  });
  await user.click(dialog.getByRole("button", { name: "Try again" }));
  const choice = await dialog.findByRole<HTMLSelectElement>("combobox", { name: "To" });
  expect(choice.value).toBe("");
  expect(confirm.disabled).toBe(true);
  await user.selectOptions(choice, archive.id);
  expect(confirm.disabled).toBe(false);
});

const atArchive = { ...project, location_id: archive.id, location_name: archive.name };

test.each([
  ["the original location", { body: project }],
  ["a different project", { body: { ...atArchive, id: "other" } }],
  ["an incomplete project", { body: { ...atArchive, revision_id: "" } }],
  ["an unconfirmed status", { status: 202, body: atArchive }],
  ["no JSON", { status: 200 }],
  ["a lost connection", () => Promise.reject(new TypeError("offline"))],
] as const)("a move reply with %s stays retryable", async (_, reply) => {
  fakeApi({
    [`GET ${libraryApi}/proj-1`]: { body: { ...project, can_move: true } },
    [`GET ${storagePath}`]: { body: { locations: [workshop, archive] } },
    [`POST ${libraryApi}/proj-1/move`]: reply,
  });
  const user = openPage(projectPath);
  await user.click(await screen.findByRole("button", { name: "Move project" }));
  const dialog = within(await screen.findByRole("dialog"));
  await user.selectOptions(await dialog.findByRole("combobox", { name: "To" }), archive.id);
  await user.click(dialog.getByRole("button", { name: "Move project" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("move_unconfirmed");
  expect(dialog.getByText(workshop.name)).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Retry move" })).toBeTruthy();
});

test("project detail keeps a previously saved listing navigable with its original path", async () => {
  const source = "https://www.printables.com/model/old\uFEFFclip";
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: { ...project, source_url: source } } });
  openPage(projectPath);
  const link = await screen.findByRole("link", { name: "View on Printables" });
  expect(link.getAttribute("href")).toBe("https://www.printables.com/model/old%EF%BB%BFclip");
});

test("project detail displays a non-web source as attribution without linking to it", async () => {
  const source = "file:///local-model.3mf";
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: { ...project, source_url: source } } });
  openPage(projectPath);
  expect(await screen.findByText(source)).toBeTruthy();
  expect(screen.queryByRole("link", { name: /View on/ })).toBeNull();
});

test("each saved project has one scannable row using its resolved title and available file facts", async () => {
  fakeApi({ [`GET ${libraryApi}`]: { body: { ...empty, projects: [richProject, { ...project, id: "another" }] } } });
  openPage(libraryPath);
  const saved = within(await screen.findByRole("region", { name: "Saved projects" }));
  const rows = saved.getAllByRole("listitem");
  expect(rows).toHaveLength(2);
  const row = within(nth(rows, 0));
  expect(row.getByRole("link", { name: project.title }).getAttribute("href")).toBe(projectPath);
  expect(row.getByText("MakerWorld · Ada Workshop")).toBeTruthy();
  expect(row.getByText("First line", { exact: false })).toBeTruthy();
  expect(row.queryByText(richProject.discovery.snippet)).toBeNull();
  expect(row.getByText("1 file · 2 plates")).toBeTruthy();
  expect(row.getByRole("img").getAttribute("src")).toBe(`${libraryApi}/proj-1/cover`);
  const legacy = within(nth(rows, 1));
  expect(legacy.getByText("1 file")).toBeTruthy();
  expect(legacy.queryByRole("img")).toBeNull();
});

test("the detail uses the embedded description as literal text and preserves its line breaks", async () => {
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: richProject } });
  openPage(projectPath);
  const about = await screen.findByRole("region", { name: "About this project" });
  expect(within(about).getByText(/<b>Plain text only<\/b>/).textContent).toBe(richProject.details.description);
  const files = within(screen.getByRole("region", { name: "Files" }));
  const jumps = within(screen.getByRole("navigation", { name: "Project sections" }));
  expect(jumps.getByRole("link", { name: "About" }).getAttribute("href")).toBe(`#${about.id}`);
  const link = jumps.getByRole<HTMLAnchorElement>("link", { name: "Browse files" });
  expect(document.querySelector(link.hash)).toBe(screen.getByRole("region", { name: "Files" }));
  expect(files.getByRole("heading", { name: "Two-plate profile" })).toBeTruthy();
  expect(files.getByText("desk-bracket.3mf · Revision 1 · 44.8 MB · 2 plates")).toBeTruthy();
  expect(screen.getByRole("link", { name: "View on MakerWorld" }).getAttribute("href")).toBe(richProject.source_url);
});

test("a broken embedded cover falls back to Discover, then to the file format if both fail", async () => {
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: richProject } });
  openPage(projectPath);
  const cover = await screen.findByRole("img", { name: `Cover for ${project.title}` });
  expect(cover.getAttribute("src")).toBe(`${libraryApi}/proj-1/cover`);
  fireEvent.error(cover);
  const fallback = screen.getByRole("img", { name: `Cover for ${project.title}` });
  expect(fallback.getAttribute("src")).toBe(richProject.discovery.thumbnail_url);
  expect(fallback.getAttribute("referrerpolicy")).toBe("no-referrer");
  fireEvent.error(fallback);
  expect(screen.queryByRole("img")).toBeNull();
});

test("Discover supplies the initial cover and About text when embedded details are absent", async () => {
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: { ...richProject, details: null } } });
  openPage(projectPath);
  const about = await screen.findByRole("region", { name: "About this project" });
  expect(within(about).getByText(richProject.discovery.snippet)).toBeTruthy();
  expect(screen.getByRole("img").getAttribute("src")).toBe(richProject.discovery.thumbnail_url);
  expect(screen.getByRole("heading", { name: project.title })).toBeTruthy();
});

test("reopening an incomplete project picks up recovered details without waiting for the cache to expire", async () => {
  const detailRoute = `GET ${libraryApi}/proj-1`;
  const api = fakeApi({
    [`GET ${libraryApi}`]: { body: { ...empty, projects: [project] } },
    [detailRoute]: { body: { ...project, details: null } },
  });
  const user = openPage(projectPath);
  expect(await screen.findByRole("heading", { name: project.title })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "About this project" })).toBeNull();

  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  api.route(detailRoute, { body: richProject });
  await user.click(await screen.findByRole("link", { name: project.title }));
  expect(await screen.findByRole("region", { name: "About this project" })).toBeTruthy();
});

test("reopening a completed project within 30 seconds reuses its cached details", async () => {
  const api = fakeApi({
    [`GET ${libraryApi}`]: { body: { ...empty, projects: [project] } },
    [`GET ${libraryApi}/proj-1`]: { body: richProject },
  });
  const user = openPage(projectPath);
  expect(await screen.findByRole("region", { name: "About this project" })).toBeTruthy();

  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  await user.click(await screen.findByRole("link", { name: project.title }));
  expect(screen.getByRole("region", { name: "About this project" })).toBeTruthy();
  expect(api.sent("GET", `${libraryApi}/proj-1`)).toHaveLength(1);
});

describe("pending project details", () => {
  const detailPath = `${libraryApi}/proj-1`;
  const detailRoute = `GET ${detailPath}`;
  const pending = { ...project, details: null, details_pending: true };
  const recovered = { ...richProject, title: "Embedded bracket", details_pending: false };
  const advancePoll = () => act(async () => jest.advanceTimersByTime(1_500));

  beforeEach(() => {
    jest.useFakeTimers();
  });
  afterEach(() => {
    jest.useRealTimers();
  });

  test("the open detail picks up recovered presentation and stops polling", async () => {
    const api = fakeApi({ [detailRoute]: { body: pending } });
    openPage(projectPath);
    await act(async () => {});
    expect(screen.getByRole("heading", { name: project.title })).toBeTruthy();
    expect(screen.queryByRole("region", { name: "About this project" })).toBeNull();

    api.route(detailRoute, { body: recovered });
    await advancePoll();
    expect(screen.getByRole("heading", { name: recovered.title })).toBeTruthy();
    expect(screen.getByRole("region", { name: "About this project" })).toBeTruthy();
    expect(screen.getByRole("img", { name: `Cover for ${recovered.title}` }).getAttribute("src")).toBe(
      `${detailPath}/cover`,
    );

    await advancePoll();
    expect(api.sent("GET", detailPath)).toHaveLength(2);
  });

  test.each([
    { flag: "false", details_pending: false },
    { flag: "omitted", details_pending: undefined },
  ])("incomplete details don't poll when details_pending is $flag", async ({ details_pending }) => {
    const api = fakeApi({ [detailRoute]: { body: { ...pending, details_pending } } });
    openPage(projectPath);
    await act(async () => {});
    expect(screen.getByRole("heading", { name: project.title })).toBeTruthy();

    await advancePoll();
    expect(api.sent("GET", detailPath)).toHaveLength(1);
  });

  test("the open detail recovers from a failed poll without hiding the saved project", async () => {
    const api = fakeApi({ [detailRoute]: { body: pending } });
    openPage(projectPath);
    await act(async () => {});

    api.route(detailRoute, { status: 503 });
    await advancePoll();
    expect(screen.getByRole("alert").getAttribute("data-error")).toBe("refresh_failed");
    expect(screen.getByRole("heading", { name: project.title })).toBeTruthy();

    api.route(detailRoute, { body: recovered });
    await advancePoll();
    expect(screen.getByRole("heading", { name: recovered.title })).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("leaving the detail stops polling even while enrichment is pending", async () => {
    const api = fakeApi({ [detailRoute]: { body: pending }, [`GET ${libraryApi}`]: { body: empty } });
    openPage(projectPath);
    await act(async () => {});
    fireEvent.click(screen.getByRole("link", { name: "Back to Library" }));
    await advancePoll();
    expect(screen.getByRole("heading", { name: "No saved projects yet" })).toBeTruthy();
    expect(api.sent("GET", detailPath)).toHaveLength(1);
  });

  test.each([
    { outcome: "still pending", reply: { body: pending } },
    { outcome: "failing", reply: { status: 503 } },
  ])("the detail stops after 22 polls when each one is $outcome", async ({ reply }) => {
    const api = fakeApi({ [detailRoute]: { body: pending } });
    openPage(projectPath);
    await act(async () => {});
    api.route(detailRoute, reply);

    for (let interval = 0; interval < 25; interval++) await advancePoll();
    expect(api.sent("GET", detailPath)).toHaveLength(23);
  });
});

test("missing project detail stays in Library with a way back", async () => {
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { status: 404 }, [`GET ${libraryApi}`]: { body: empty } });
  const user = openPage(projectPath);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("project_not_found");
  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  expect(await screen.findByRole("heading", { name: "No saved projects yet" })).toBeTruthy();
});

test("a temporary detail error can be retried without going back to Library", async () => {
  const api = fakeApi({ [`GET ${libraryApi}/proj-1`]: { status: 503 } });
  const user = openPage(projectPath);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(screen.getByRole("heading", { name: "Project" })).toBeTruthy();
  api.route(`GET ${libraryApi}/proj-1`, { body: project });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("heading", { name: "Desk bracket" })).toBeTruthy();
});

test("an import requires a 3MF and a web URL without requiring or replacing an edited name", async () => {
  fakeApi({ ...oneLocation, [`GET ${libraryApi}`]: { body: empty } });
  const user = openPage(listingPath, { applyAccept: false });
  const file = await screen.findByLabelText<HTMLInputElement>("3MF file");
  const title = screen.getByRole<HTMLInputElement>("textbox", { name: "Project name" });
  const url = screen.getByRole<HTMLInputElement>("textbox", { name: "Original listing URL" });
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  expect(save.disabled).toBe(true);
  expect(file.accept).toBe(".3mf");
  expect(url.getAttribute("aria-describedby")).toBeTruthy();
  expect(screen.getByText(/for attribution only/i)).toBeTruthy();

  await user.upload(file, new File(["mesh"], "not-a-3mf.stl"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("not_3mf");
  await user.upload(file, new File(["mesh"], "desk-bracket.3MF"));
  expect(title.value).toBe("");
  expect(title.placeholder).toBe("desk-bracket");
  await user.type(title, "My bracket");
  await user.upload(file, new File(["mesh"], "other.3mf"));
  expect(title.value).toBe("My bracket");
  await user.type(url, "file:///does-not-get-fetched");
  expect(save.disabled).toBe(true);
  await user.clear(url);
  await user.type(url, project.source_url);
  expect(save.disabled).toBe(false);
  await user.clear(title);
  expect(save.disabled).toBe(false);
});

test("manual handoff rejects unfinished files and ambiguous listing addresses before upload", async () => {
  const api = fakeApi({ ...oneLocation, [`GET ${libraryApi}`]: { body: empty } });
  const user = openPage(listingPath, { applyAccept: false });
  const file = await screen.findByLabelText<HTMLInputElement>("3MF file");
  const address = screen.getByLabelText("Original listing URL");
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  await screen.findByText(workshop.name);
  await user.type(address, richProject.source_url);
  const partials = [
    { partial: new File([], "clip.3mf"), problem: "empty" },
    { partial: new File(["incomplete"], "clip.3mf.part"), problem: "unfinished" },
  ];
  for (const { partial, problem } of partials) {
    await user.upload(file, partial);
    expect(save.disabled).toBe(true);
    expect(screen.getByRole("alert").getAttribute("data-error")).toBe(problem);
  }
  await user.upload(file, new File(["download"], "clip.3mf"));
  expect(save.disabled).toBe(false);
  for (const url of ["https://@makerworld.com/x", "https:///printables.com", "https://example.org/a\\b"]) {
    fireEvent.change(address, { target: { value: url } });
    expect(save.disabled).toBe(true);
  }
  expect(api.sent("POST", libraryApi)).toHaveLength(0);
});

test("a saved listing never uses a source site as an automatic cover fallback", async () => {
  const discovery = { thumbnail_url: "https://imgs.search.brave.com.example.org/cover.png" };
  fakeApi({ [`GET ${libraryApi}/proj-1`]: { body: { ...project, discovery } } });
  openPage(projectPath);
  await screen.findByRole("heading", { name: project.title });
  expect(screen.queryByRole("img")).toBeNull();
});

test("a rejected local package must be replaced before a manual save", async () => {
  fakeApi({
    ...oneLocation,
    [`GET ${libraryApi}`]: { body: empty },
    [`POST ${libraryApi}`]: { status: 413, body: { error: "The upload exceeds the 3MF size or part limit." } },
  });
  const user = openPage(listingPath);
  await user.upload(await screen.findByLabelText("3MF file"), new File(["mesh"], project.file_name));
  await user.type(screen.getByRole("textbox", { name: "Original listing URL" }), project.source_url);
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  await user.click(save);
  expect((await screen.findByRole("alert")).textContent).toBe("The upload exceeds the 3MF size or part limit.");
  expect(save.disabled).toBe(true);
  const file = screen.getByLabelText<HTMLInputElement>("3MF file");
  expect(file.files?.length).toBe(0);
  await user.upload(file, new File(["smaller"], "smaller.3mf"));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(save.disabled).toBe(false);
});

test("only a confirmed receipt miss for the original profile resends the same multipart attempt", async () => {
  const headers = { "X-Prism3D-Import-Scope": "writer" };
  const api = fakeApi({
    [`GET ${storagePath}`]: { body: { locations: [archive, workshop, offline] } },
    [`GET ${libraryApi}`]: { body: empty, headers },
    [`POST ${libraryApi}`]: { status: 503, body: { error: "Object storage did not respond." } },
  });
  const user = openPage(listingPath);
  const file = await screen.findByLabelText<HTMLInputElement>("3MF file");
  const destination = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Save to" });
  expect(destination.value).toBe(workshop.id);
  expect(screen.getByRole<HTMLOptionElement>("option", { name: /Offsite Storage.*Unavailable/ }).disabled).toBe(true);
  await user.selectOptions(destination, archive.id);
  await user.upload(file, new File(["local package"], project.file_name));
  const title = screen.getByRole<HTMLInputElement>("textbox", { name: "Project name" });
  await user.clear(title);
  await user.type(title, project.title);
  const url = screen.getByRole<HTMLInputElement>("textbox", { name: "Original listing URL" });
  await user.type(url, project.source_url);
  const creator = screen.getByRole<HTMLInputElement>("textbox", { name: "Creator (optional)" });
  await user.type(creator, project.creator);
  const license = screen.getByRole<HTMLInputElement>("textbox", { name: "License (optional)" });
  expect(screen.queryAllByText(/permission to store/i).length).toBe(0);
  await user.type(license, project.license);
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  await withSaveIdEntropy(() => user.click(save));
  expect((await screen.findByRole("alert")).textContent).toBe("Object storage did not respond.");
  expect(window.location.pathname).toBe(importPath);
  expect(title.value).toBe(project.title);
  expect(url.value).toBe(project.source_url);
  expect(creator.value).toBe(project.creator);
  expect(license.value).toBe(project.license);
  expect(file.files?.[0]?.name).toBe(project.file_name);
  expect(screen.getByText(archive.name)).toBeTruthy();
  expect(screen.queryByRole("combobox", { name: "Save to" })).toBeNull();

  const first = nth(api.sent("POST", libraryApi), 0).body;
  if (!(first instanceof FormData)) throw new Error("Expected a multipart import.");
  expect(Object.fromEntries(first)).toMatchObject({
    location_id: archive.id,
    import_id: knownSaveId,
    title: project.title,
    source_url: project.source_url,
    creator: project.creator,
    license: project.license,
  });
  expect(first.getAll("file")).toHaveLength(1);
  const uploaded = first.get("file");
  if (!(uploaded instanceof File)) throw new Error("Expected an imported file.");
  expect(await uploaded.text()).toBe("local package");

  const path = `${libraryApi}/receipts/${knownSaveId}`;
  api.route(`GET ${path}`, { status: 404, headers });
  api.route(`POST ${libraryApi}`, {
    status: 200,
    body: { ...project, location_id: archive.id, location_name: archive.name },
  });
  await user.click(screen.getByRole("button", { name: "Retry import" }));
  expect(await screen.findByRole("heading", { name: project.title })).toBeTruthy();
  expect(nth(api.sent("GET", path), 0).headers.get("X-Prism3D-Import-Scope")).toBe("writer");
  for (const post of api.sent("POST", libraryApi)) expect(post.headers.get("X-Prism3D-Import-Scope")).toBe("writer");
  expect(window.location.pathname).toBe(projectPath);
  const retry = nth(api.sent("POST", libraryApi), 1).body;
  if (!(retry instanceof FormData)) throw new Error("Expected a multipart retry.");
  expect(retry.get("import_id")).toBe(knownSaveId);
  expect(retry.get("location_id")).toBe(archive.id);
  const retried = retry.get("file");
  if (!(retried instanceof File)) throw new Error("Expected a retried file.");
  expect(retried.name).toBe(project.file_name);
});

test("an interrupted import stays pinned across ambiguous lookups and a rejected replay", async () => {
  const headers = { "X-Prism3D-Import-Scope": "ada" };
  const api = fakeApi({
    ...oneLocation,
    [`GET ${libraryApi}`]: { body: empty, headers },
    [`POST ${libraryApi}`]: { status: 502 },
  });
  const user = openPage(listingPath);
  await user.upload(await screen.findByLabelText("3MF file"), new File(["mesh"], project.file_name));
  await user.type(screen.getByRole("textbox", { name: "Original listing URL" }), project.source_url);
  await user.click(await screen.findByRole("button", { name: "Save project" }));
  await screen.findByRole("alert");
  const first = nth(api.sent("POST", libraryApi), 0).body as FormData;
  const path = `${libraryApi}/receipts/${first.get("import_id")}`;
  const retry = async () => user.click(await screen.findByRole("button", { name: "Retry import" }));
  for (const reply of [
    { status: 404 },
    { status: 404, headers: { "X-Prism3D-Import-Scope": "other" } },
    { status: 412 },
    { status: 503 },
    { body: { project_id: "wrong", entries: [] } },
    { body: { ...project, source_url: "https://other.example/" } },
  ]) {
    api.route(`GET ${path}`, reply);
    await retry();
    await screen.findByRole("alert");
    expect(api.sent("POST", libraryApi)).toHaveLength(1);
  }
  api.route(`GET ${path}`, { status: 404, headers });
  const rejected = Promise.withResolvers<{ status: number; body: unknown }>();
  api.route(`POST ${libraryApi}`, () => rejected.promise);
  await retry();
  await within(screen.getByRole("form", { name: "Import 3MF" })).findByRole("status");
  const [original, replay] = firstItems(api.sent("POST", libraryApi), 2);
  expect((replay.body as FormData).get("import_id")).toBe((original.body as FormData).get("import_id"));
  rejected.resolve({ status: 422, body: { code: "invalid_file", error: "This package cannot be opened." } });
  await screen.findByRole("alert");
  expect(screen.getByLabelText("3MF file").closest("fieldset")?.disabled).toBe(true);
  expect((await screen.findByRole<HTMLButtonElement>("button", { name: "Retry import" })).disabled).toBe(false);
  api.route(`GET ${path}`, { body: { ...project, location_id: archive.id, location_name: archive.name } });
  await retry();
  expect(await screen.findByRole("heading", { name: project.title })).toBeTruthy();
  expect(api.sent("POST", libraryApi)).toHaveLength(2);
});

test("a pending manual save stays on import and a 201 opens the saved project", async () => {
  const pending = Promise.withResolvers<{ status: number; body: unknown }>();
  const saved = { ...project, creator: null, license: null };
  const api = fakeApi({
    ...oneLocation,
    [`GET ${libraryApi}`]: { body: empty },
    [`POST ${libraryApi}`]: ({ headers }) =>
      headers.get("X-Prism3D-Upload") === "1" ? pending.promise : { status: 403, body: { error: "Upload refused." } },
  });
  const user = openPage(listingPath);
  await user.upload(await screen.findByLabelText("3MF file"), new File(["mesh"], project.file_name));
  await user.type(screen.getByRole("textbox", { name: "Original listing URL" }), project.source_url);
  await user.click(screen.getByRole("button", { name: "Save project" }));
  expect(await screen.findByText("Saving project…")).toBeTruthy();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save project" }).disabled).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true);
  expect(window.location.pathname).toBe(importPath);
  const request = nth(api.sent("POST", libraryApi), 0);
  expect(request.headers.has("Content-Type")).toBe(false);
  const body = request.body as FormData;
  expect(body.get("location_id")).toBe(workshop.id);
  expect(body.has("title")).toBe(false);
  expect(body.has("search_title")).toBe(false);
  expect(body.has("search_snippet")).toBe(false);
  expect(body.has("search_thumbnail_url")).toBe(false);
  expect(screen.queryByText(/from Discover/i)).toBeNull();
  expect(body.has("creator")).toBe(false);
  expect(body.has("license")).toBe(false);
  pending.resolve({ status: 201, body: saved });
  const title = await screen.findByRole("heading", { name: project.title });
  expect(window.location.pathname).toBe(projectPath);
  expect(document.activeElement).toBe(title);
  expect(screen.queryByText("License")).toBeNull();
  expect(screen.queryByText(/by Ada Workshop/)).toBeNull();
});

const discoverMetadata = {
  search_title: richProject.discovery.title,
  search_snippet: richProject.discovery.snippet,
  search_thumbnail_url: richProject.discovery.thumbnail_url,
};

test.each([
  {
    entry: "pasted matching URL",
    source: richProject.source_url,
    metadata: discoverMetadata,
  },
  {
    entry: "edited URL",
    source: `${richProject.source_url}0`,
    metadata: { search_title: null, search_snippet: null, search_thumbnail_url: null },
  },
])("manual import from Discover with $entry", async ({ source, metadata }) => {
  const api = fakeApi({
    ...oneLocation,
    [`GET ${libraryApi}`]: { body: empty },
    [`GET ${settingsPath}`]: { body: withMakerWorld },
    [`POST ${searchPath}`]: {
      body: {
        ...emptyPage,
        results: [
          { ...richProject.discovery, url: richProject.source_url, domain: "makerworld.com" },
          {
            title: "Another model",
            url: "https://makerworld.com/en/models/4200",
            domain: "makerworld.com",
            snippet: null,
          },
        ],
      },
    },
    [`POST ${libraryApi}`]: { status: 201, body: richProject },
  });
  const user = openPage("/projects/");
  await user.type(await screen.findByRole("searchbox"), "bracket{Enter}");
  await screen.findByRole("article", { name: richProject.discovery.title });
  expect(api.sent("GET", storagePath)).toHaveLength(0);
  await user.click(screen.getByRole("link", { name: "Import 3MF" }));
  const url = await screen.findByRole<HTMLInputElement>("textbox", { name: "Original listing URL" });
  expect(url.value).toBe("");
  await user.type(url, source);
  expect(Boolean(screen.queryByText(/using the matching Discover result/i))).toBe(metadata.search_title !== null);
  await user.upload(screen.getByLabelText("3MF file"), new File(["mesh"], project.file_name));
  await user.click(screen.getByRole("button", { name: "Save project" }));
  expect(await screen.findByRole("heading", { name: project.title })).toBeTruthy();
  const body = nth(api.sent("POST", libraryApi), 0).body as FormData;
  expect(body.get("source_url")).toBe(source);
  expect(body.get("title")).toBeNull();
  expect({
    search_title: body.get("search_title"),
    search_snippet: body.get("search_snippet"),
    search_thumbnail_url: body.get("search_thumbnail_url"),
  }).toEqual(metadata);
  expect(api.sent("POST", searchPath)).toHaveLength(1);
});

test.each([
  ["no JSON", { status: 502 }],
  ["an error instead of the project", { status: 200, body: { error: "Unrelated proxy reply" } }],
  ["no revision ID", { status: 201, body: { ...project, revision_id: "" } }],
  ["no location", { status: 201, body: { ...project, location_id: "" } }],
  ["no location revision", { status: 201, body: { ...project, location_revision: undefined } }],
  ["a missing nullable field", { status: 201, body: { ...project, creator: undefined } }],
  ["an unconfirmed save", { status: 202, body: project }],
] as const)("a save reply with %s leaves the user on the import form", async (_, reply) => {
  fakeApi({ ...oneLocation, [`GET ${libraryApi}`]: { body: empty }, [`POST ${libraryApi}`]: reply });
  const user = openPage(listingPath);
  const file = await screen.findByLabelText<HTMLInputElement>("3MF file");
  await user.upload(file, new File(["mesh"], project.file_name));
  await user.type(screen.getByRole("textbox", { name: "Original listing URL" }), project.source_url);
  await user.click(screen.getByRole("button", { name: "Save project" }));
  expect((await screen.findByRole("alert")).textContent).toBe("Could not save the project. Try again.");
  expect(window.location.pathname).toBe(importPath);
  expect(file.files?.[0]?.name).toBe(project.file_name);
});

test("a storage read failure and an unavailable default block saving until a location is chosen", async () => {
  const api = fakeApi({
    [`GET ${libraryApi}`]: { body: empty },
    [`GET ${storagePath}`]: { status: 503 },
  });
  const user = openPage(listingPath);
  await user.upload(await screen.findByLabelText("3MF file"), new File(["mesh"], project.file_name));
  await user.type(screen.getByRole("textbox", { name: "Original listing URL" }), project.source_url);
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  expect(save.disabled).toBe(true);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  api.route(`GET ${storagePath}`, { body: { locations: [archive, { ...workshop, available: false }] } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  const choice = await screen.findByRole("combobox", { name: "Save to" });
  expect(save.disabled).toBe(true);
  await user.selectOptions(choice, archive.id);
  expect(save.disabled).toBe(false);
});

test("repeated manual submission before the pending state paints starts just one upload", async () => {
  const api = fakeApi({
    ...oneLocation,
    [`GET ${libraryApi}`]: { body: empty },
    [`POST ${libraryApi}`]: () => Promise.reject(new TypeError("offline")),
  });
  const user = openPage(listingPath);
  await user.upload(await screen.findByLabelText("3MF file"), new File(["mesh"], project.file_name));
  await user.type(screen.getByRole("textbox", { name: "Original listing URL" }), project.source_url);
  const form = screen.getByRole("form", { name: "Import 3MF" });
  act(() => {
    fireEvent.submit(form);
    fireEvent.submit(form);
  });
  expect(await screen.findByRole("button", { name: "Retry import" })).toBeTruthy();
  expect(api.sent("POST", libraryApi)).toHaveLength(1);
});

test("a stale destination still requires consent after a failed refresh, keeping the form", async () => {
  const api = fakeApi({
    ...oneLocation,
    [`GET ${libraryApi}`]: { body: empty },
    [`POST ${libraryApi}`]: { status: 409, body: { error: "Location removed." } },
  });
  const user = openPage(listingPath);
  await user.upload(await screen.findByLabelText("3MF file"), new File(["mesh"], project.file_name));
  await user.type(screen.getByRole("textbox", { name: "Original listing URL" }), project.source_url);
  await user.type(screen.getByRole("textbox", { name: "Project name" }), "Keep this title");
  await screen.findByText(workshop.name);
  api.route(`GET ${storagePath}`, { status: 503 });
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  await user.click(save);
  expect(await screen.findByText("Location removed.")).toBeTruthy();
  expect(await screen.findByText(/could not load storage locations/i)).toBeTruthy();
  expect(screen.queryByText(workshop.name)).toBeNull();
  expect(save.disabled).toBe(true);

  api.route(`GET ${storagePath}`, { body: { locations: [{ ...archive, is_default: true }] } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  const use = await screen.findByRole("button", { name: "Use Design Archive" });
  expect(save.disabled).toBe(true);
  api.route(`POST ${libraryApi}`, { status: 201, body: { ...atArchive, title: "Keep this title" } });
  await user.click(use);
  await user.click(save);
  expect(await screen.findByRole("heading", { name: "Keep this title" })).toBeTruthy();
  expect(screen.getByText(archive.name)).toBeTruthy();
  const [first, second] = firstItems(
    api.sent("POST", libraryApi).map(({ body }) => body as FormData),
    2,
  );
  expect(first.get("location_id")).toBe(workshop.id);
  expect(second.get("location_id")).toBe(archive.id);
  expect(second.get("import_id")).not.toBe(first.get("import_id"));
  expect(second.get("title")).toBe("Keep this title");
  expect((second.get("file") as File).name).toBe(project.file_name);
});
