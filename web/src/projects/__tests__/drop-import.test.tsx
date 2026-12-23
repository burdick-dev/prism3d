import { expect, test } from "bun:test";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi, type Sent } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import type { SearchResult } from "../data/api";
import { fileProblem } from "../data/import-file";
import { importScopeHeader } from "../data/upload";
import {
  archive,
  emptyPage,
  offline,
  searchPath,
  settingsPath,
  storagePath,
  withMakerWorld,
  workshop,
} from "./fixtures";

const library = "/api/projects/library";
const grouped = `${library}/grouped`;
const listing = {
  title: "CMYKW Chameleon Statue",
  url: "https://makerworld.com/en/models/42#profileId-123",
  domain: "makerworld.com",
  snippet: "Toolchanger Color Mixing",
  thumbnail_url: "https://imgs.search.brave.com/chameleon",
};
const file = (name = "colors.3mf") => new File(["fixture"], name);

function drop(zone: HTMLElement, files: File[]) {
  return fireEvent.drop(zone, { dataTransfer: { files, items: [] } });
}

function plan(request: Sent) {
  return JSON.parse(String((request.body as FormData).get("plan")));
}

function saved(request: Sent) {
  const entries = plan(request).entries.map(({ id }: { id: string }) => ({
    id,
    file_id: `file-${id}`,
    revision_id: `rev-${id}`,
  }));
  return { status: 201, body: { project_id: "saved", entries } };
}

async function begin(results: SearchResult[] = [listing], locations = [workshop]) {
  const api = fakeApi({
    [`GET ${library}`]: {
      body: { storage_configured: true, projects: [] },
      headers: { [importScopeHeader]: "writer" },
    },
    [`GET ${storagePath}`]: { body: { locations } },
    [`GET ${settingsPath}`]: { body: withMakerWorld },
    [`POST ${searchPath}`]: { body: { ...emptyPage, results } },
    [`POST ${grouped}`]: saved,
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  await user.type(await screen.findByRole("searchbox"), "clip{Enter}");
  const triggers = await screen.findAllByRole("button", { name: "Import this model" });
  const trigger = nth(triggers, triggers.length - 1);
  await user.click(trigger);
  const dialog = screen.getByRole<HTMLDialogElement>("dialog");
  const zone = within(dialog).getByRole("group", { name: "Design files" });
  return { api, user, trigger, dialog, zone };
}

const save = () => screen.findByRole<HTMLButtonElement>("button", { name: "Save to Library" });

function expectNoUpload(api: ReturnType<typeof fakeApi>) {
  expect(api.sent("POST", grouped)).toHaveLength(0);
  expect(api.sent("POST", library)).toHaveLength(0);
}

test("the dialog keeps the listing, opens no upload on cancel and restores the invoking result", async () => {
  const { api, user, trigger } = await begin();
  expect(screen.getByRole("dialog", { name: "Import from MakerWorld" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open MakerWorld" }).getAttribute("href")).toBe(listing.url);
  expect(screen.getByText(/print profile on MakerWorld/i)).toBeTruthy();
  expect(screen.queryAllByText(/permission/i).length).toBe(0);
  expect(screen.getByText(/Nothing is sent/i)).toBeTruthy();
  fireEvent(screen.getByLabelText("Choose files"), new Event("cancel", { bubbles: true }));
  expect(screen.getByRole("dialog")).toBeTruthy();
  fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
  expect(screen.queryByRole("dialog")).toBeNull();
  await user.click(trigger);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement === trigger).toBe(true);
  expect(window.location.pathname).toBe("/projects/");
  expectNoUpload(api);
});

test("a late close notification cannot dismiss a reopened Discover review", async () => {
  const { api, dialog, trigger, user } = await begin();
  act(() => dialog.close());
  expect(document.activeElement === trigger).toBe(true);
  await user.click(trigger);
  const reopened = screen.getByRole<HTMLDialogElement>("dialog");
  drop(within(reopened).getByRole("group", { name: "Design files" }), [file()]);
  await within(reopened).findByText(workshop.name);
  fireEvent(reopened, new Event("close"));
  expect(reopened.open).toBe(true);
  expect(within(reopened).getByRole("form", { name: "Review import" })).toBeTruthy();
  expectNoUpload(api);
});

test("a listing can become a private bookmark without submitting files or putting the URL in history", async () => {
  const { api, user, dialog } = await begin();
  api.route("GET /api/projects/designs", { body: { scope: "writer", revision: "one", items: [] } });
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await user.click(screen.getByRole("link", { name: "Save a link only" }));
  expect((await screen.findByLabelText<HTMLInputElement>("Address")).value).toBe(listing.url);
  expect(screen.getByLabelText<HTMLInputElement>("Title").value).toBe(listing.title);
  expect(JSON.stringify(window.history.state)).not.toContain(listing.url);
  expect(window.location.search).toBe("?new=link");
  expectNoUpload(api);
});

test("same-title profiles stay distinguishable and review keeps the exact link until explicitly saved", async () => {
  const results = ["123", "456"].map((listing_profile_id) => ({
    ...listing,
    listing_profile_id,
    url: `https://makerworld.com/en/models/42#profileId-${listing_profile_id}`,
  }));
  const { api, zone, user, dialog } = await begin(results);
  expect(within(dialog).getByText(`${listing.title} · Profile 456`)).toBeTruthy();
  fireEvent.dragEnter(zone);
  expect(screen.getByText("Release to review")).toBeTruthy();
  fireEvent.dragLeave(zone);
  expect(drop(zone, [file(), file("plate.step")])).toBe(false);
  await within(dialog).findByText(workshop.name);
  expectNoUpload(api);
  await user.click(await save());
  await waitFor(() => expect(window.location.pathname).toBe("/library/saved"));
  const [request] = firstItems(api.sent("POST", grouped), 1);
  expect(request.headers.get(importScopeHeader)).toBe("writer");
  const group = plan(request);
  expect(group.entries).toHaveLength(2);
  for (const item of group.entries) expect(item.attribution).toEqual({ source_url: nth(results, 1).url });
  expect(group.discovery).toEqual({
    title: listing.title,
    snippet: listing.snippet,
    thumbnail_url: listing.thumbnail_url,
  });
  expect(group.destination.title).toBeUndefined();
});

test("changing the initial listing drops its search presentation and never forwards a community image", async () => {
  const url = "https://www.printables.com/model/123-clip/files?lang=en";
  const result = { ...listing, url, domain: "printables.com", thumbnail_url: "https://media.printables.com/clip" };
  const { api, user, dialog } = await begin([result]);
  expect(screen.getByText(/files on Printables/i)).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open Printables" }).getAttribute("href")).toBe(url);
  expect(screen.queryByAltText("")).toBeNull();
  await user.upload(screen.getByLabelText("Choose files"), file());
  await user.click(await within(dialog).findByText("Edit details"));
  const input = screen.getByLabelText<HTMLInputElement>("Original listing URL");
  expect(input.value).toBe(url);
  await user.clear(input);
  await user.type(input, "https://example.org/new");
  await user.click(await save());
  await waitFor(() => expect(api.sent("POST", grouped)).toHaveLength(1));
  const group = plan(nth(api.sent("POST", grouped), 0));
  expect(group.discovery).toBeUndefined();
  expect(group.entries[0].attribution).toEqual({ source_url: "https://example.org/new" });
});

test("a pending upload stays modal, prevents navigation and accepts only a verified receipt", async () => {
  const { api, user, dialog, zone } = await begin();
  const pending = Promise.withResolvers<ReturnType<typeof saved>>();
  api.route(`POST ${grouped}`, () => pending.promise);
  drop(zone, [file()]);
  await within(dialog).findByText(workshop.name);
  await user.click(await save());
  await within(dialog).findByText(/Saving to Library/);
  act(() => dialog.close());
  expect(dialog.open).toBe(true);
  expect(drop(document.body, [file()])).toBe(false);
  expect(window.location.pathname).toBe("/projects/");
  expect(api.sent("POST", grouped)).toHaveLength(1);
  pending.resolve(saved(nth(api.sent("POST", grouped), 0)));
  await waitFor(() => expect(window.location.pathname).toBe("/library/saved"));
});

test("only the selected result resumes a lost response and no file is resent on a receipt hit", async () => {
  const other = { title: "Cable clip", url: "https://models.example/clip", domain: "models.example", snippet: null };
  const { api, user, zone, dialog } = await begin([listing, other], [workshop, archive]);
  api.route(`POST ${grouped}`, { status: 502 });
  expect(within(dialog).queryByAltText("")).toBeNull();
  drop(zone, [file()]);
  await user.selectOptions(await screen.findByLabelText("Save to"), archive.id);
  await user.click(await save());
  await within(dialog).findByRole("alert");
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  const selected = within(screen.getByRole("article", { name: other.title }));
  await user.click(selected.getByRole("button", { name: "Resume import" }));
  const original = nth(api.sent("POST", grouped), 0);
  const group = plan(original);
  expect(group.location_id).toBe(archive.id);
  expect(group.entries[0].attribution.source_url).toBe(other.url);
  const path = `${library}/receipts/${group.import_id}`;
  api.route(`GET ${path}`, { body: saved(original).body });
  await user.click(await screen.findByRole("button", { name: "Check receipt" }));
  await waitFor(() => expect(window.location.pathname).toBe("/library/saved"));
  expect(api.sent("POST", grouped)).toHaveLength(1);
  const lookups = api.sent("GET", path);
  expect(lookups.map(({ headers }) => headers.get(importScopeHeader))).toEqual(["writer", "writer"]);
});

test("invalid drops stay in the dialog and never fetch links or submit files", async () => {
  const { api, zone, dialog } = await begin();
  expect(fireEvent.dragOver(zone)).toBe(false);
  expect(drop(zone, [])).toBe(false);
  expect(within(dialog).getByRole("alert").getAttribute("data-error")).toBe("no_files");
  for (const [bad, reason] of [
    [file("listing.url"), "not_design"],
    [new File([], "empty.3mf"), "empty"],
    [file("partial.crdownload"), "unfinished"],
  ] as const) {
    drop(zone, [bad]);
    await waitFor(() => expect(within(dialog).getByRole("alert").getAttribute("data-error")).toBe(reason));
  }
  expectNoUpload(api);
});

test("rejects folders and partial downloads but accepts large 3MF originals", () => {
  const name = "model.3mf";
  const size = 64 * 1024 * 1024;
  expect(fileProblem([{ name, size }], true)?.code).toBe("folder");
  expect(fileProblem([{ name: " .3MF", size }], false)?.code).toBe("not_3mf");
  expect(fileProblem([{ name: "model.3mf.DOWNLOAD", size }], false)?.code).toBe("unfinished");
  expect(fileProblem([{ name, size }], false)).toBeNull();
  expect(fileProblem([{ name, size: size + 1 }], false)).toBeNull();
  expect(fileProblem([{ name, size: 2 ** 32 }], false)).toBeNull();
});

test("an unavailable destination allows review but prevents saving", async () => {
  const { api, zone, dialog } = await begin([listing], [offline]);
  drop(zone, [file()]);
  await within(dialog).findByText(/No available storage/);
  expect((await save()).disabled).toBe(true);
  expectNoUpload(api);
});

test("a rejected destination can be refreshed and explicitly chosen without losing the file", async () => {
  const { api, user, zone, dialog } = await begin();
  drop(zone, [file()]);
  await within(dialog).findByText(workshop.name);
  api.route(`GET ${storagePath}`, { body: { locations: [offline, { ...archive, is_default: true }] } });
  api.route(`POST ${grouped}`, { status: 409, body: { error: "Location removed." } });
  await user.click(await save());
  await within(dialog).findByText("Location removed.");
  await user.click(screen.getByRole("button", { name: "Refresh locations" }));
  const choice = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Save to" });
  expect(choice.value).toBe("");
  expect((await save()).disabled).toBe(true);
  await user.selectOptions(choice, archive.id);
  api.route(`POST ${grouped}`, saved);
  await user.click(await save());
  await waitFor(() => expect(window.location.pathname).toBe("/library/saved"));
  const second = plan(nth(api.sent("POST", grouped), 1));
  expect(second.location_id).toBe(archive.id);
  expect(second.discovery.title).toBe(listing.title);
});
