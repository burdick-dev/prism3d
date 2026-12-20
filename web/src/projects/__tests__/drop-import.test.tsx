import { expect, test } from "bun:test";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import type { SearchResult } from "../data/api";
import { fileProblem } from "../data/import-file";
import { useSaveProject } from "../data/use-library";
import { ImportDialog } from "../library/import-download";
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
const listing = {
  title: "CMYKW Chameleon Statue",
  url: "https://makerworld.com/en/models/42#profileId-123",
  domain: "makerworld.com",
  snippet: "Toolchanger Color Mixing",
  thumbnail_url: "https://imgs.search.brave.com/chameleon",
};
const saved = {
  id: "chameleon",
  source_url: listing.url,
  title: "Embedded chameleon",
  creator: "Henryk",
  file_name: "colors.3mf",
  license: null,
  revision_id: "rev-1",
  location_id: workshop.id,
  location_revision: "6a73ad50-dfe8-456e-a838-a69f8f8fa06a",
  location_name: workshop.name,
  can_move: true,
};
const file = () => new File(["fixture"], saved.file_name);

function beginImport(locations = [workshop]) {
  const api = fakeApi({
    [`GET ${storagePath}`]: { body: { locations } },
    [`POST ${library}`]: { status: 201, body: saved },
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  function Dialog() {
    return <ImportDialog result={listing} save={useSaveProject()} dismiss={() => view.unmount()} />;
  }
  const view = render(
    <QueryClientProvider client={new QueryClient()}>
      <Dialog />
    </QueryClientProvider>,
  );
  const zone = screen.getByRole("group", { name: "3MF file" });
  return { api, user, zone };
}

function drop(zone: HTMLElement, files: File[]) {
  return fireEvent.drop(zone, { dataTransfer: { files, items: [] } });
}

async function discover(results: SearchResult[]) {
  const api = fakeApi({
    [`GET ${library}`]: { body: { storage_configured: true, projects: [] } },
    [`GET ${storagePath}`]: { body: { locations: [workshop] } },
    [`GET ${settingsPath}`]: { body: withMakerWorld },
    [`POST ${searchPath}`]: { body: { ...emptyPage, results } },
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  await user.type(await screen.findByRole("searchbox"), "clip{Enter}");
  return { api, user };
}

test("only the selected result resumes an interrupted import, even without a snippet or preview", async () => {
  const other = { title: "Cable clip", url: "https://models.example/clip", domain: "models.example", snippet: null };
  const { api, user } = await discover([listing, other]);
  api.route(`POST ${library}`, { status: 502 });
  const selected = within(await screen.findByRole("article", { name: other.title }));
  await user.click(selected.getByRole("button", { name: "Import this model" }));
  const dialog = within(screen.getByRole("dialog", { name: "Import from models.example" }));
  expect(dialog.getByRole("link", { name: "Open models.example" }).getAttribute("href")).toBe(other.url);
  expect(dialog.queryByAltText("")).toBeNull();
  await dialog.findByText(workshop.name);
  drop(dialog.getByRole("group", { name: "3MF file" }), [file()]);
  await dialog.findByRole("alert");
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  const first = within(screen.getByRole("article", { name: listing.title }));
  expect(first.getByRole("button", { name: "Import this model" })).toBeTruthy();
  await user.click(selected.getByRole("button", { name: "Resume import" }));
  expect(screen.getByText(saved.file_name)).toBeTruthy();
  const original = api.sent("POST", library)[0].body as FormData;
  const path = `${library}/receipts/${original.get("import_id")}`;
  api.route(`GET ${path}`, { status: 200, body: { ...saved, source_url: other.url } });
  await user.click(screen.getByRole("button", { name: "Retry import" }));
  expect(await screen.findByRole("heading", { name: saved.title })).toBeTruthy();
  expect(api.sent("GET", path)).toHaveLength(1);
  expect(api.sent("POST", library)).toHaveLength(1);
  expect(original.get("source_url")).toBe(other.url);
  expect(original.get("search_title")).toBe(other.title);
  expect(original.has("search_snippet")).toBe(false);
  expect(original.has("search_thumbnail_url")).toBe(false);
});

test("the dialog keeps the selected listing link and can be dismissed without uploading", async () => {
  const { api, user } = beginImport();
  expect(screen.getByRole("dialog", { name: "Import from MakerWorld" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open MakerWorld" }).getAttribute("href")).toBe(listing.url);
  expect(screen.getByText(/print profile on MakerWorld/i)).toBeTruthy();
  expect(screen.queryAllByText(/permission/i).length).toBe(0);
  expect(screen.getByText(/uploads.*listing/i)).toBeTruthy();
  expect(screen.getByText(listing.title)).toBeTruthy();
  expect(screen.getByAltText("").getAttribute("src")).toBe(listing.thumbnail_url);
  expect(screen.getByText(/local copy stays/i)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(window.location.pathname).toBe("/projects/");
  expect(api.sent("POST", library)).toHaveLength(0);
});

test("same-title profiles stay distinguishable through selection without changing the saved title", async () => {
  const results = ["123", "456"].map((listing_profile_id) => ({
    ...listing,
    listing_profile_id,
    url: `https://makerworld.com/en/models/42#profileId-${listing_profile_id}`,
  }));
  const { api, user } = await discover(results);
  api.route(`POST ${library}`, { status: 201, body: { ...saved, source_url: results[1].url } });
  await screen.findByRole("article", { name: `${listing.title} · Profile 123` });
  const selected = within(screen.getByRole("article", { name: `${listing.title} · Profile 456` }));
  await user.click(selected.getByRole("button", { name: "Import this model" }));
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByText(`${listing.title} · Profile 456`)).toBeTruthy();
  await dialog.findByText(workshop.name);
  drop(dialog.getByRole("group", { name: "3MF file" }), [file()]);
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
  const body = api.sent("POST", library)[0].body as FormData;
  expect(body.get("source_url")).toBe(results[1].url);
  expect(body.get("search_title")).toBe(listing.title);
});

test("Printables handoff never loads or forwards a community image", async () => {
  const url = "https://www.printables.com/model/123-clip/files?lang=en";
  const result = { ...listing, url, domain: "printables.com", thumbnail_url: "https://media.printables.com/clip" };
  const { api, user } = await discover([result]);
  api.route(`POST ${library}`, { status: 201, body: { ...saved, source_url: url } });
  await user.click(await screen.findByRole("button", { name: "Import this model" }));
  const dialog = within(screen.getByRole("dialog", { name: "Import from Printables" }));
  expect(dialog.getByText(/files on Printables/i)).toBeTruthy();
  expect(dialog.getByRole("link", { name: "Open Printables" }).getAttribute("href")).toBe(url);
  expect(screen.queryByAltText("")).toBeNull();
  await dialog.findByText(workshop.name);
  expect(api.sent("POST", library)).toHaveLength(0);
  drop(dialog.getByRole("group", { name: "3MF file" }), [file()]);
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
  const body = api.sent("POST", library)[0].body as FormData;
  expect(body.get("source_url")).toBe(url);
  expect(body.has("search_thumbnail_url")).toBe(false);
  expect(body.has("creator")).toBe(false);
  expect(body.has("license")).toBe(false);
});

test("dropping a file saves immediately with the result context and opens the confirmed revision", async () => {
  const { api, zone } = beginImport();
  const pending = Promise.withResolvers<{ status: number; body: typeof saved }>();
  api.route(`POST ${library}`, () => pending.promise);
  expect(await screen.findByText(workshop.name)).toBeTruthy();
  fireEvent.dragEnter(zone);
  expect(screen.getByText("Release to import")).toBeTruthy();
  fireEvent.dragLeave(zone);
  expect(screen.queryByText("Release to import")).toBeNull();
  expect(drop(zone, [file()])).toBe(false);
  expect(await screen.findByText(saved.file_name)).toBeTruthy();
  expect(screen.getByRole("status").textContent).toContain("Workshop Library");
  const dialog = screen.getByRole<HTMLDialogElement>("dialog");
  act(() => dialog.close());
  expect(dialog.open).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true);
  expect(window.location.pathname).toBe("/projects/");
  expect(drop(document.body, [file()])).toBe(false);
  expect(api.sent("POST", library)).toHaveLength(1);
  const body = api.sent("POST", library)[0].body as FormData;
  expect(body.get("location_id")).toBe(workshop.id);
  expect(body.get("source_url")).toBe(listing.url);
  expect(body.get("search_title")).toBe(listing.title);
  expect(body.get("search_snippet")).toBe(listing.snippet);
  expect(body.get("search_thumbnail_url")).toBe(listing.thumbnail_url);
  expect(body.has("title")).toBe(false);
  pending.resolve({ status: 201, body: saved });
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
});

test("an interrupted picker upload recovers its receipt without resending the file", async () => {
  const { api, user } = beginImport([workshop, archive]);
  await user.selectOptions(await screen.findByRole("combobox", { name: "Save to" }), archive.id);
  api.route(`POST ${library}`, { status: 502 });
  const picker = screen.getByLabelText<HTMLInputElement>("Choose file");
  await user.upload(picker, file());
  await screen.findByRole("alert");
  expect(screen.getByText(saved.file_name)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Choose file" })).toBeNull();
  expect(screen.getByText(archive.name)).toBeTruthy();
  const first = api.sent("POST", library)[0].body as FormData;
  api.route(`GET ${library}/receipts/${first.get("import_id")}`, {
    status: 200,
    body: { ...saved, location_id: archive.id, location_name: archive.name },
  });
  await user.click(screen.getByRole("button", { name: "Retry import" }));
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
  const requests = api.sent("POST", library).map((request) => request.body as FormData);
  expect(requests).toHaveLength(1);
  expect(requests[0].get("import_id")).toBeTruthy();
  expect(first.get("location_id")).toBe(archive.id);
  expect((first.get("file") as File).name).toBe(saved.file_name);
});

test("invalid drops stay in the same dialog and do not fetch links or submit files", async () => {
  const { api, zone } = beginImport();
  await screen.findByText(workshop.name);
  fireEvent.dragEnter(zone);
  expect(fireEvent.dragOver(zone)).toBe(false);
  expect(drop(zone, [])).toBe(false);
  expect(screen.getByText(/drop your downloaded 3mf here/i)).toBeTruthy();
  expect(screen.getByRole("alert").textContent).toMatch(/link|downloaded file/i);
  drop(zone, [file(), file()]);
  expect(screen.getByRole("alert").textContent).toMatch(/one/i);
  drop(zone, [new File(["link"], "listing.url")]);
  expect(screen.getByRole("alert").textContent).toMatch(/\.3mf/i);
  drop(zone, [new File([], "empty.3mf")]);
  expect(screen.getByRole("alert").textContent).toMatch(/empty/i);
  drop(zone, [new File(["partial"], "clip.3mf.crdownload")]);
  expect(screen.getByRole("alert").textContent).toMatch(/finish/i);
  expect(api.sent("POST", library)).toHaveLength(0);
});

test("rejects folders and partial downloads but accepts large 3MF originals", () => {
  const name = "model.3mf";
  const size = 64 * 1024 * 1024;
  expect(fileProblem([{ name, size }], true)).toMatch(/folder/i);
  expect(fileProblem([{ name: " .3MF", size }], false)).toMatch(/choose a \.3mf/i);
  expect(fileProblem([{ name: "model.3mf.DOWNLOAD", size }], false)).toMatch(/finish/i);
  expect(fileProblem([{ name, size }], false)).toBeNull();
  expect(fileProblem([{ name, size: size + 1 }], false)).toBeNull();
  expect(fileProblem([{ name, size: 2 ** 32 }], false)).toBeNull();
});

test("a rejected package can be replaced without leaving a stale error", async () => {
  const { api, zone } = beginImport();
  await screen.findByText(workshop.name);
  api.route(`POST ${library}`, { status: 422, body: { code: "invalid_file", error: "Invalid package." } });
  drop(zone, [file()]);
  expect((await screen.findByRole("alert")).textContent).toBe("Invalid package.");
  drop(screen.getByRole("group", { name: "3MF file" }), []);
  expect(screen.getByRole("alert").textContent).toMatch(/link/i);
  api.route(`POST ${library}`, { status: 201, body: saved });
  drop(screen.getByRole("group", { name: "3MF file" }), [new File(["new"], "replacement.3MF")]);
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
});

test("a missing or unavailable destination prevents drops and picking without hiding the listing", async () => {
  const { api, zone } = beginImport([offline]);
  expect(screen.getByRole("link", { name: "Open MakerWorld" })).toBeTruthy();
  const choose = screen.getByRole<HTMLButtonElement>("button", { name: "Choose file" });
  expect(choose.disabled).toBe(true);
  expect(screen.queryByText("Drop your downloaded 3MF here")).toBeNull();
  expect(drop(zone, [file()])).toBe(false);
  expect(await screen.findByText(/Unavailable/)).toBeTruthy();
  expect(screen.getByText(/choose an available location/i)).toBeTruthy();
  expect(choose.disabled).toBe(true);
  expect(drop(zone, [file()])).toBe(false);
  expect(api.sent("POST", library)).toHaveLength(0);
});

test("a stale drop can be retried at an explicitly selected location without losing the file or listing", async () => {
  const { api, zone, user } = beginImport();
  await screen.findByText(workshop.name);
  api.route(`GET ${storagePath}`, { body: { locations: [offline, { ...archive, is_default: true }] } });
  api.route(`POST ${library}`, { status: 409, body: { error: "Location removed." } });
  drop(zone, [file()]);
  expect((await screen.findByRole("alert")).textContent).toContain("Location removed.");
  expect(screen.getByText(saved.file_name)).toBeTruthy();
  const choice = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Save to" });
  const retry = screen.getByRole<HTMLButtonElement>("button", { name: "Retry import" });
  expect(choice.value).toBe("");
  expect(retry.disabled).toBe(true);
  await user.selectOptions(choice, archive.id);
  api.route(`POST ${library}`, {
    status: 201,
    body: { ...saved, location_id: archive.id, location_name: archive.name },
  });
  await user.click(retry);
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
  const second = api.sent("POST", library)[1].body as FormData;
  expect(second.get("location_id")).toBe(archive.id);
  expect(second.get("search_title")).toBe(listing.title);
  expect((second.get("file") as File).name).toBe(saved.file_name);
});
