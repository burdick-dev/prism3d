import { expect, test } from "bun:test";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { fileProblem } from "../data/import-file";
import { useSaveProject } from "../data/use-library";
import { ImportDialog } from "../library/import-download";

const library = "/api/projects/library";
const listing = {
  title: "CMYKW Chameleon Statue",
  url: "https://makerworld.com/en/models/42",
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
};
const file = () => new File(["fixture"], saved.file_name);

function beginImport() {
  const api = fakeApi({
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

test("the dialog keeps the selected listing link and can be dismissed without uploading", async () => {
  const { api, user } = beginImport();
  expect(screen.getByRole("dialog", { name: "Import from MakerWorld" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open MakerWorld" }).getAttribute("href")).toBe(listing.url);
  expect(screen.getByText(listing.title)).toBeTruthy();
  expect(screen.getByAltText("").getAttribute("src")).toBe(listing.thumbnail_url);
  expect(screen.getByText(/local copy stays/i)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(window.location.pathname).toBe("/projects/");
  expect(api.sent("POST", library)).toHaveLength(0);
});

test("dropping a file saves immediately with the result context and opens the confirmed revision", async () => {
  const { api, zone } = beginImport();
  const pending = Promise.withResolvers<{ status: number; body: typeof saved }>();
  api.route(`POST ${library}`, () => pending.promise);
  fireEvent.dragEnter(zone);
  expect(screen.getByText("Release to import")).toBeTruthy();
  fireEvent.dragLeave(zone);
  expect(screen.queryByText("Release to import")).toBeNull();
  expect(drop(zone, [file()])).toBe(false);
  expect(await screen.findByText(saved.file_name)).toBeTruthy();
  expect(screen.getByRole("status").textContent).toContain("Workshop Library");
  expect(window.location.pathname).toBe("/projects/");
  expect(drop(document.body, [file()])).toBe(false);
  expect(api.sent("POST", library)).toHaveLength(1);
  const body = api.sent("POST", library)[0].body as FormData;
  expect(body.get("source_url")).toBe(listing.url);
  expect(body.get("search_title")).toBe(listing.title);
  expect(body.get("search_snippet")).toBe(listing.snippet);
  expect(body.get("search_thumbnail_url")).toBe(listing.thumbnail_url);
  expect(body.has("title")).toBe(false);
  pending.resolve({ status: 201, body: saved });
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
});

test("file picker and interrupted retry keep the original upload ID and file", async () => {
  const { api, user } = beginImport();
  api.route(`POST ${library}`, { status: 502 });
  const picker = screen.getByLabelText<HTMLInputElement>("Choose file");
  await user.upload(picker, file());
  await screen.findByRole("alert");
  expect(screen.getByText(saved.file_name)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Choose file" })).toBeNull();
  api.route(`POST ${library}`, { status: 200, body: saved });
  await user.click(screen.getByRole("button", { name: "Retry import" }));
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
  const requests = api.sent("POST", library).map((request) => request.body as FormData);
  expect(requests).toHaveLength(2);
  expect(requests[0].get("import_id")).toBeTruthy();
  expect(requests[1].get("import_id")).toBe(requests[0].get("import_id"));
  expect((requests[1].get("file") as File).name).toBe(saved.file_name);
});

test("invalid drops stay in the same dialog and do not fetch links or submit files", () => {
  const { api, zone } = beginImport();
  expect(fireEvent.dragOver(zone)).toBe(false);
  expect(drop(zone, [])).toBe(false);
  expect(screen.getByRole("alert").textContent).toMatch(/link|downloaded file/i);
  drop(zone, [file(), file()]);
  expect(screen.getByRole("alert").textContent).toMatch(/one/i);
  drop(zone, [new File(["link"], "listing.url")]);
  expect(screen.getByRole("alert").textContent).toMatch(/\.3mf/i);
  drop(zone, [new File([], "empty.3mf")]);
  expect(screen.getByRole("alert").textContent).toMatch(/empty/i);
  expect(api.sent("POST", library)).toHaveLength(0);
});

test("rejects folders even with a 3MF name, and accepts files up to exactly 64 MiB", () => {
  const name = "model.3mf";
  const size = 64 * 1024 * 1024;
  expect(fileProblem([{ name, size }], true)).toMatch(/folder/i);
  expect(fileProblem([{ name, size }], false)).toBeNull();
  expect(fileProblem([{ name, size: size + 1 }], false)).toMatch(/64 MiB/);
});

test("a rejected package can be replaced without leaving a stale error", async () => {
  const { api, zone } = beginImport();
  api.route(`POST ${library}`, { status: 422, body: { error: "Invalid package." } });
  drop(zone, [file()]);
  expect((await screen.findByRole("alert")).textContent).toBe("Invalid package.");
  drop(screen.getByRole("group", { name: "3MF file" }), []);
  expect(screen.getByRole("alert").textContent).toMatch(/link/i);
  api.route(`POST ${library}`, { status: 201, body: saved });
  drop(screen.getByRole("group", { name: "3MF file" }), [new File(["new"], "replacement.3MF")]);
  await waitFor(() => expect(window.location.pathname).toBe(`/projects/library/${saved.id}`));
});
