import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { archive, emptyPage, searchPath, settings, settingsPath, storagePath, workshop } from "./fixtures";

const library = "/api/projects/library";
const grouped = `${library}/grouped`;
const scope = "X-Prism3D-Import-Scope";
const inbox = "/api/projects/inbox";
const downloads = "Designs & prints";
const file = { name: "zebra.3mf", size: 2_500_000, version: "v+1=", modified_at: 1_700_000_000 };
const listing = {
  title: "Zebra",
  url: "https://printables.com/model/42",
  domain: "printables.com",
  snippet: "Two colors",
  thumbnail_url: "https://imgs.search.brave.com/zebra",
};
const saved = {
  id: "zebra",
  title: "Striped zebra",
  source_url: listing.url,
  file_name: file.name,
  creator: null,
  license: null,
  revision_id: "rev-1",
  location_id: archive.id,
  location_name: archive.name,
  location_revision: "revision",
  can_move: true,
};

function open(path: string, inboxes: string[]) {
  const api = fakeApi({
    [`GET ${library}`]: { body: { storage_configured: true, projects: [], inboxes }, headers: { [scope]: "writer" } },
    [`GET ${storagePath}`]: { body: { locations: [workshop, archive] } },
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: { body: { ...emptyPage, results: [listing] } },
    [`GET ${inbox}`]: ({ query }) =>
      new URLSearchParams(query).get("name") === downloads
        ? { body: { files: [file], truncated: false } }
        : { body: { files: [], truncated: false } },
    [`POST ${library}`]: { status: 201, body: saved },
  });
  window.history.replaceState(null, "", path);
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return { api, user };
}

test("Discover only imports on request and recovers the receipt without reopening the Inbox", async () => {
  const { api, user } = open("/projects/", ["Shared", downloads]);
  await user.type(await screen.findByRole("searchbox"), "zebra{Enter}");
  await user.click(await screen.findByRole("button", { name: "Import this model" }));
  const dialog = within(screen.getByRole("dialog"));
  expect(api.sent("GET", inbox)).toHaveLength(0);
  await user.click(dialog.getByRole("button", { name: "Choose from Inbox" }));
  expect(await dialog.findByText(/no 3mf files/i)).toBeTruthy();
  await user.selectOptions(dialog.getByRole("combobox", { name: "Inbox folder" }), downloads);
  const start = await dialog.findByRole("button", { name: "Select zebra.3mf" });
  expect(dialog.getByText(/2.5 MB/)).toBeTruthy();
  expect(dialog.getByText(/original.*untouched/i)).toBeTruthy();
  expect(api.sent("POST", library)).toHaveLength(0);

  api.route(`POST ${grouped}`, () => Promise.reject(new TypeError("offline")));
  await user.click(start);
  await user.selectOptions(await dialog.findByRole("combobox", { name: "Save to" }), archive.id);
  expect(api.sent("POST", grouped)).toHaveLength(0);
  await user.click(dialog.getByRole("button", { name: "Save to Library" }));
  await dialog.findByRole("alert");
  expect(dialog.getByText(listing.title)).toBeTruthy();
  expect(dialog.getByLabelText<HTMLSelectElement>("Save to").value).toBe(archive.id);
  expect(dialog.queryByRole("button", { name: "Choose from Inbox" })).toBeNull();
  const [first] = firstItems(api.sent("POST", grouped), 1);
  const body = first.body as FormData;
  const plan = JSON.parse(String(body.get("plan")));
  const path = `${library}/receipts/${plan.import_id}`;
  api.route(`GET ${path}`, {
    status: 200,
    body: { project_id: saved.id, entries: [{ id: plan.entries[0].id, file_id: "f", revision_id: "r" }] },
  });
  api.route(`GET ${library}/${saved.id}`, { body: saved });
  await user.click(dialog.getByRole("button", { name: "Check receipt" }));
  expect(await screen.findByRole("heading", { name: saved.title })).toBeTruthy();
  expect(first.headers.get("X-Prism3D-Upload")).toBe("1");
  expect([...body.keys()]).toEqual(["plan"]);
  expect(plan.location_id).toBe(archive.id);
  expect(plan.entries[0]).toMatchObject({
    attribution: { source_url: listing.url },
    inbox: { name: downloads, file_name: file.name, version: file.version },
  });
  expect(api.sent("POST", grouped)).toHaveLength(1);
  expect(api.sent("GET", path)).toHaveLength(2);
  expect(api.sent("GET", inbox)).toHaveLength(2);
});

const manual = "/projects/library/import?source=listing";

test("the Discover Inbox replaces the drop target and can switch back without saving", async () => {
  const { api, user } = open("/projects/", [downloads]);
  await user.type(await screen.findByRole("searchbox"), "zebra{Enter}");
  await user.click(await screen.findByRole("button", { name: "Import this model" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(dialog.getByRole("button", { name: "Choose from Inbox" }));
  await dialog.findByRole("button", { name: "Select zebra.3mf" });
  expect(dialog.queryByRole("group", { name: "Design files" })).toBeNull();
  await user.click(dialog.getByRole("button", { name: "Use a local file" }));
  expect(dialog.getByRole("group", { name: "Design files" })).toBeTruthy();
  expect(api.sent("POST", grouped)).toHaveLength(0);
});

test("Discover keeps the Inbox version and listing while a rejected destination is corrected", async () => {
  const { api, user } = open("/projects/", [downloads]);
  await user.type(await screen.findByRole("searchbox"), "zebra{Enter}");
  await user.click(await screen.findByRole("button", { name: "Import this model" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(dialog.getByRole("button", { name: "Choose from Inbox" }));
  const error = "Choose a valid storage location.";
  api.route(`POST ${grouped}`, { status: 422, body: { error } });
  await user.click(await dialog.findByRole("button", { name: "Select zebra.3mf" }));
  await user.selectOptions(await dialog.findByRole("combobox", { name: "Save to" }), archive.id);
  await user.click(dialog.getByRole("button", { name: "Save to Library" }));
  expect((await dialog.findByRole("alert")).textContent).toBe(error);
  expect(dialog.getByText(file.name)).toBeTruthy();
  expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Save to" }).value).toBe(archive.id);

  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  await user.click(screen.getByRole("button", { name: "Resume import" }));
  const destination = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Save to" });
  expect(destination.value).toBe(archive.id);
  await user.selectOptions(destination, workshop.id);
  api.route(`POST ${grouped}`, ({ body }) => {
    const plan = JSON.parse(String((body as FormData).get("plan")));
    return {
      status: 201,
      body: { project_id: saved.id, entries: [{ id: plan.entries[0].id, file_id: "file", revision_id: "rev" }] },
    };
  });
  api.route(`GET ${library}/${saved.id}`, { body: saved });
  await user.click(screen.getByRole("button", { name: "Save to Library" }));
  expect(await screen.findByRole("heading", { name: saved.title })).toBeTruthy();
  const retry = nth(api.sent("POST", grouped), 1).body as FormData;
  const plan = JSON.parse(String(retry.get("plan")));
  expect(plan.location_id).toBe(workshop.id);
  expect(plan.entries[0]).toMatchObject({
    attribution: { source_url: listing.url },
    inbox: { name: downloads, file_name: file.name, version: file.version },
  });
});

test.each([
  [{ status: 422, body: { code: "invalid_file", error: "Unsupported 3MF package." } }, "Unsupported 3MF package."],
  [{ status: 422 }, undefined],
  [{ status: 413, body: { error: "Unpacking limit exceeded." } }, "Unpacking limit exceeded."],
] as const)("Discover can replace a rejected Inbox selection in the same folder (%p)", async (reply, reason) => {
  const { api, user } = open("/projects/", ["Shared", downloads]);
  await user.type(await screen.findByRole("searchbox"), "zebra{Enter}");
  await user.click(await screen.findByRole("button", { name: "Import this model" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(dialog.getByRole("button", { name: "Choose from Inbox" }));
  await user.selectOptions(dialog.getByRole("combobox", { name: "Inbox folder" }), downloads);
  api.route(`POST ${grouped}`, reply);
  await user.click(await dialog.findByRole("button", { name: "Select zebra.3mf" }));
  await dialog.findByRole("combobox", { name: "Save to" });
  await user.click(dialog.getByRole("button", { name: "Save to Library" }));
  const alert = await dialog.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("rejected");
  if (reason) expect(alert.textContent).toBe(reason);
  expect(dialog.getByText(listing.title)).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Retry import" })).toBeNull();
  await user.click(dialog.getByRole("button", { name: "Remove" }));
  await user.click(dialog.getByRole("button", { name: "Choose from Inbox" }));
  expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Inbox folder" }).value).toBe(downloads);
  expect(await dialog.findByRole("button", { name: "Select zebra.3mf" })).toBeTruthy();
  expect(api.sent("POST", grouped)).toHaveLength(1);
});

test("no Inbox controls or reads when Discover has no names and Library omits them", async () => {
  const { api, user } = open("/projects/", []);
  await user.type(await screen.findByRole("searchbox"), "zebra{Enter}");
  await user.click(await screen.findByRole("button", { name: "Import this model" }));
  await screen.findByRole("button", { name: "Choose files" });
  expect(screen.queryAllByText(/inbox/i)).toHaveLength(0);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(api.sent("GET", library)).toHaveLength(1);
  api.route(`GET ${library}`, { body: { storage_configured: true, projects: [] } });
  await user.click(screen.getByRole("link", { name: "Import 3MF" }));
  await screen.findByLabelText("3MF file");
  expect(screen.queryAllByText(/inbox/i)).toHaveLength(0);
  expect(api.sent("GET", inbox)).toHaveLength(0);
});

test("a single Inbox refreshes in server order and a failed refresh hides stale files", async () => {
  const { api, user } = open(manual, [downloads]);
  const older = { ...file, name: "ant.3mf", modified_at: 1_600_000_000 };
  api.route(`GET ${inbox}`, { body: { files: [file, older], truncated: true } });
  await user.click(await screen.findByRole("button", { name: "Choose from Inbox" }));
  expect(await screen.findByText(downloads)).toBeTruthy();
  expect(screen.queryByRole("combobox", { name: "Inbox folder" })).toBeNull();
  expect(await screen.findByText(/partial list.*refresh/i)).toBeTruthy();
  const rows = screen.getAllByRole("button", { name: /^Select / });
  expect(rows[0]).toBe(screen.getByRole("button", { name: "Select zebra.3mf" }));
  expect(rows[1]).toBe(screen.getByRole("button", { name: "Select ant.3mf" }));

  const refresh = screen.getByRole("button", { name: "Refresh Inbox" });
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`GET ${inbox}`, () => pending.promise);
  await user.click(refresh);
  expect(await screen.findByText(/loading inbox/i)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^Select / })).toBeNull();
  pending.resolve({ status: 503 });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("inbox_unavailable");
  expect(screen.queryByRole("button", { name: /^Select / })).toBeNull();
  api.route(`GET ${inbox}`, { body: { files: [], truncated: false } });
  await user.click(refresh);
  expect(await screen.findByText(/no 3mf files/i)).toBeTruthy();
});

test("a capped scan without matches does not claim the Inbox has no 3MF files", async () => {
  const { api, user } = open(manual, [downloads]);
  api.route(`GET ${inbox}`, { body: { files: [], truncated: true } });
  await user.click(await screen.findByRole("button", { name: "Choose from Inbox" }));
  expect(await screen.findByText(/partial list.*refresh/i)).toBeTruthy();
  expect(screen.queryByText(/no 3mf files/i)).toBeNull();
});

test("manual Inbox selection replaces a local file, but saves only with a listing and explicit submission", async () => {
  const { api, user } = open(manual, [downloads]);
  const local = await screen.findByLabelText("3MF file");
  await user.upload(local, new File(["local"], "local.3mf"));
  const choose = screen.getByRole("button", { name: "Choose from Inbox" });
  await user.click(choose);
  await user.click(await screen.findByRole("button", { name: "Select zebra.3mf" }));
  expect(document.activeElement).toBe(choose);
  expect(screen.getByRole("status").textContent).toContain(file.name);
  expect(screen.getByLabelText<HTMLInputElement>("3MF file").files?.length).toBe(0);
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  expect(save.disabled).toBe(true);
  await user.selectOptions(screen.getByRole("combobox", { name: "Save to" }), archive.id);
  await user.type(screen.getByLabelText("Original listing URL"), listing.url);
  await user.type(screen.getByLabelText("Creator (optional)"), "Ada");
  await user.type(screen.getByLabelText("Project name"), saved.title);
  await user.type(screen.getByLabelText("License (optional)"), "CC BY");
  expect(api.sent("POST", library)).toHaveLength(0);
  await user.click(save);
  expect(await screen.findByRole("heading", { name: saved.title })).toBeTruthy();
  expect(Object.fromEntries(nth(api.sent("POST", library), 0).body as FormData)).toEqual({
    import_id: expect.any(String),
    location_id: archive.id,
    source_url: listing.url,
    title: saved.title,
    creator: "Ada",
    license: "CC BY",
    inbox: downloads,
    inbox_file: file.name,
    inbox_version: file.version,
  });
});

test("manual selection can switch back to a local upload without sending Inbox fields", async () => {
  const { api, user } = open(manual, [downloads]);
  await user.click(await screen.findByRole("button", { name: "Choose from Inbox" }));
  await user.click(await screen.findByRole("button", { name: "Select zebra.3mf" }));
  await user.upload(screen.getByLabelText("3MF file"), new File(["local"], "local.3mf"));
  expect(screen.queryByText(/zebra.3mf/)).toBeNull();
  await user.type(screen.getByLabelText("Original listing URL"), listing.url);
  await user.click(screen.getByRole("button", { name: "Save project" }));
  expect(await screen.findByRole("heading", { name: saved.title })).toBeTruthy();
  const body = nth(api.sent("POST", library), 0).body as FormData;
  expect((body.get("file") as File).name).toBe("local.3mf");
  expect(body.has("inbox")).toBe(false);
  expect(body.has("inbox_file")).toBe(false);
  expect(body.has("inbox_version")).toBe(false);
});

test("manual import can correct overlong text without reselecting the Inbox file or destination", async () => {
  const { api, user } = open(manual, [downloads]);
  await user.click(await screen.findByRole("button", { name: "Choose from Inbox" }));
  await user.click(await screen.findByRole("button", { name: "Select zebra.3mf" }));
  await user.selectOptions(screen.getByRole("combobox", { name: "Save to" }), archive.id);
  await user.type(screen.getByLabelText("Original listing URL"), listing.url);
  await user.type(screen.getByLabelText("Creator (optional)"), "Ada");
  const title = screen.getByLabelText<HTMLInputElement>("Project name");
  await user.click(title);
  await user.paste("x".repeat(4097));
  const error = "Import text fields must be at most 4096 bytes.";
  api.route(`POST ${library}`, { status: 422, body: { error } });
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  await user.click(save);
  expect((await screen.findByRole("alert")).textContent).toBe(error);
  expect(screen.getByRole("status").textContent).toContain(file.name);
  expect(title.value).toHaveLength(4097);
  await user.clear(title);
  await user.type(title, saved.title);
  api.route(`POST ${library}`, { status: 201, body: saved });
  await user.click(save);
  expect(await screen.findByRole("heading", { name: saved.title })).toBeTruthy();
  const retry = nth(api.sent("POST", library), 1).body as FormData;
  expect(Object.fromEntries(retry)).toMatchObject({
    location_id: archive.id,
    source_url: listing.url,
    creator: "Ada",
    title: saved.title,
    inbox: downloads,
    inbox_file: file.name,
    inbox_version: file.version,
  });
});

test("a rejected Inbox version requires a fresh choice without losing the manual attribution", async () => {
  const { api, user } = open(manual, ["Shared", downloads]);
  const choose = await screen.findByRole("button", { name: "Choose from Inbox" });
  await user.click(choose);
  await user.selectOptions(screen.getByRole("combobox", { name: "Inbox folder" }), downloads);
  await user.click(await screen.findByRole("button", { name: "Select zebra.3mf" }));
  await user.type(screen.getByLabelText("Original listing URL"), listing.url);
  await user.type(screen.getByLabelText("Creator (optional)"), "Ada");
  await user.selectOptions(screen.getByRole("combobox", { name: "Save to" }), archive.id);
  api.route(`POST ${library}`, { status: 422, body: { code: "invalid_file", error: "File changed." } });
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  await user.click(save);
  expect((await screen.findByRole("alert")).textContent).toBe("File changed.");
  expect(save.disabled).toBe(true);

  api.route(`GET ${inbox}`, { body: { files: [{ ...file, version: "new" }], truncated: false } });
  await user.click(choose);
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Inbox folder" }).value).toBe(downloads);
  await user.click(await screen.findByRole("button", { name: "Select zebra.3mf" }));
  expect(screen.queryByRole("alert")).toBeNull();
  api.route(`POST ${library}`, { status: 201, body: saved });
  await user.click(save);
  expect(await screen.findByRole("heading", { name: saved.title })).toBeTruthy();
  const [first, second] = firstItems(
    api.sent("POST", library).map(({ body }) => body as FormData),
    2,
  );
  expect(second.get("import_id")).not.toBe(first.get("import_id"));
  expect(second.get("location_id")).toBe(archive.id);
  expect(second.get("source_url")).toBe(listing.url);
  expect(second.get("creator")).toBe("Ada");
  expect(second.get("inbox_version")).toBe("new");
});
