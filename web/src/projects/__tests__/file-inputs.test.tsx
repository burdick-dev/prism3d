import { expect, test } from "bun:test";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { FileDialogs } from "../library/file-dialogs";
import { RecordInputs } from "../library/record-inputs";
import { FileAction } from "../library/save-file";
import { workshop } from "./fixtures";

const files = "/api/projects/library/clip/files";
const project = {
  id: "clip",
  title: "Cable clip",
  source_url: "https://models.example/clip",
  creator: "Ada",
  license: null,
  file_name: "clip.3mf",
  revision_id: "import",
  location_id: workshop.id,
  location_name: workshop.name,
  location_revision: "1",
  file_count: 3,
  can_move: true,
};
const models = [
  { id: "base", name: "Base" },
  { id: "lid", name: "Lid" },
];
const first = {
  id: "base-1",
  parent_revision_id: null,
  file_name: "clip.step",
  saved_at: "2026-04-03T13:12:11Z",
  saved_by: "ada",
  size: 1234,
  sha256: "a".repeat(64),
  origin: "local_upload" as const,
  derivation: null,
};
const second = { ...first, id: "base-2", parent_revision_id: first.id, origin: "parent" as const };
const base = {
  id: "bottom",
  model_id: "base",
  file_name: first.file_name,
  kind: "exchange" as const,
  revisions: [first, second],
};
const lid = { ...base, id: "top", model_id: "lid", revisions: [{ ...first, id: "lid-1" }] };
const original = { ...first, id: "import", file_name: "clip.3mf", origin: "manual_import" as const };
const plate = {
  id: "print",
  model_id: null,
  file_name: original.file_name,
  kind: "print" as const,
  revisions: [original],
};
const history = { models, files: [plate, base, lid] };
const saved = { status: 201, body: { file_id: "output", revision_id: "saved" } };

function show(action: React.ReactNode, body: unknown = history) {
  const api = fakeApi({ [`GET ${files}`]: { body }, [`POST ${files}`]: saved });
  const user = userEvent.setup();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <FileDialogs>{action}</FileDialogs>
    </QueryClientProvider>,
  );
  return { api, user };
}

async function addFile(body: unknown = history) {
  const { api, user } = show(<FileAction project={project} />, body);
  await user.click(screen.getByRole("button", { name: "Add file" }));
  const dialog = within(screen.getByRole("dialog", { name: "Add file" }));
  await user.upload(dialog.getByLabelText("Project file"), new File(["slice"], "clip.gcode"));
  return { api, user, dialog, submit: dialog.getByRole<HTMLButtonElement>("button", { name: "Add file" }) };
}

const listing = "https://makerworld.com/en/models/123#profileId-1";
const alternate = "https://makerworld.com/en/models/123#profileId-2";
const profile = {
  ...original,
  size: 3,
  sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
  attribution: {
    method: "device",
    acquired_at: first.saved_at,
    user: { source_url: listing },
    embedded: { profile_title: "Fast PLA" },
  },
};
const other = {
  ...profile,
  id: "other",
  attribution: { ...profile.attribution, user: { source_url: alternate }, embedded: { profile_title: "Fine PETG" } },
};
const profiles = {
  models,
  files: [
    { ...plate, revisions: [profile, { ...second, file_name: "new.3mf", parent_revision_id: profile.id }] },
    { ...plate, id: "also-print", revisions: [other] },
  ],
};

test("same-name profiles with identical originals remain separate choices, never inferred parents", async () => {
  const { api, user, dialog, submit } = await addFile(profiles);
  const url = dialog.getByLabelText("Listing URL (optional)");
  await user.upload(dialog.getByLabelText("Project file"), new File(["abc"], "clip.3mf"));
  await user.type(url, alternate);
  const matches = within(await dialog.findByRole("group", { name: "Matching saves" }));
  await waitFor(() => expect(matches.getAllByText(/same bytes/i)).toHaveLength(2));
  const [pla, petg] = firstItems(matches.getAllByRole("listitem"), 2);
  expect(pla.textContent).toBe("Project files · clip.3mf, revision 1 · import · Fast PLASame bytes · Same name");
  expect(petg.textContent).toBe(
    "Project files · clip.3mf, revision 1 · other · Fine PETGSame bytes · Same listing · Same name",
  );
  expect(matches.getByText(/separate file/i)).toBeTruthy();
  expect(api.sent("POST", files)).toHaveLength(0);
  await user.click(submit);
  const body = nth(api.sent("POST", files), 0).body as FormData;
  expect(body.get("source_url")).toBe(alternate);
  expect(body.has("parent_revision_id")).toBe(false);
  expect(body.has("derivation")).toBe(false);
});

test("changing the local selection clears identical-byte matches, without changing the chosen action", async () => {
  const { user, dialog, api } = await addFile(profiles);
  const picker = dialog.getByLabelText("Project file");
  await user.upload(picker, new File(["abc"], "renamed.3mf"));
  await dialog.findByRole("group", { name: "Matching saves" });
  const url = dialog.getByLabelText<HTMLInputElement>("Listing URL (optional)");
  await user.type(url, alternate);
  await user.upload(picker, new File(["other"], "renamed.3mf"));
  expect(url.value).toBe("");
  expect(dialog.queryByRole("group", { name: "Matching saves" })).toBeNull();
  expect(api.sent("POST", files)).toHaveLength(0);
});

test("large originals can be saved without buffering the entire file to suggest matches", async () => {
  const size = 2 ** 32;
  const large = new File(["stub"], "clip.3mf");
  Object.defineProperty(large, "size", { value: size });
  let read = false;
  large.arrayBuffer = async () => {
    read = true;
    return new ArrayBuffer(0);
  };
  const { user, dialog, submit, api } = await addFile({
    models,
    files: [{ ...plate, revisions: [{ ...profile, size }] }],
  });
  await user.upload(dialog.getByLabelText("Project file"), large);
  await dialog.findByText(/could not compare file contents/i);
  expect(read).toBe(false);
  expect(dialog.getByText(/same name/i)).toBeTruthy();
  expect(submit.disabled).toBe(false);
  expect(api.sent("POST", files)).toHaveLength(0);
});

test("the name is still compared when the device cannot read the file for hashing", async () => {
  const { user, dialog, api } = await addFile(profiles);
  const unreadable = new File(["abc"], "clip.3mf");
  unreadable.arrayBuffer = () => Promise.reject(new Error("File unavailable"));
  await user.upload(dialog.getByLabelText("Project file"), unreadable);
  await dialog.findByText(/could not compare file contents/i);
  expect(dialog.queryByText(/same bytes/i)).toBeNull();
  expect(dialog.getAllByText(/same name/i)).toHaveLength(2);
  expect(api.sent("POST", files)).toHaveLength(0);
});

test("a renamed download keeps the chosen older parent and its new listing across a lost response", async () => {
  const { api, user } = show(<FileAction project={project} parent={{ revision: profile, number: 1 }} />, profiles);
  api.route(`POST ${files}`, { status: 502 });
  await user.click(screen.getByRole("button", { name: /Save revision from/ }));
  const dialog = within(screen.getByRole("dialog"));
  const url = dialog.getByLabelText<HTMLInputElement>("Listing URL (optional)");
  expect(url.value).toBe("");
  await user.upload(dialog.getByLabelText("Project file"), new File(["updated"], "renamed.3mf"));
  await user.type(url, alternate);
  expect(dialog.getByText(/revision 1 · import/)).toBeTruthy();
  const matches = within(dialog.getByRole("group", { name: "Matching saves" }));
  expect(matches.getByText(/Fine PETG/)).toBeTruthy();
  expect(matches.getByText(/chosen parent/i)).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Save revision" }));
  await dialog.findByRole("alert");
  expect(url.disabled).toBe(true);
  api.route(`POST ${files}`, saved);
  await user.click(dialog.getByRole("button", { name: "Retry save" }));
  const attempts = api.sent("POST", files).map(({ body }) => body as FormData);
  expect(attempts).toHaveLength(2);
  for (const body of attempts) {
    expect(body.get("parent_revision_id")).toBe(profile.id);
    expect(body.get("source_url")).toBe(alternate);
    expect(body.get("save_id")).toBe(nth(attempts, 0).get("save_id"));
  }
});

test("a rejected replay after a lost reply cannot unlock a potentially committed download", async () => {
  const { api, user, dialog, submit } = await addFile();
  const url = dialog.getByLabelText<HTMLInputElement>("Listing URL (optional)");
  await user.type(url, listing);
  api.route(`POST ${files}`, { status: 502 });
  await user.click(submit);
  await dialog.findByRole("alert");

  // A rolled-back service rejects the unfamiliar field before it looks up the save ID.
  api.route(`POST ${files}`, { status: 422, body: { error: "Unexpected or repeated file field." } });
  await user.click(dialog.getByRole("button", { name: "Retry save" }));
  await dialog.findByRole("alert");
  expect(url.disabled).toBe(true);
  expect(dialog.getByLabelText<HTMLInputElement>("Project file").disabled).toBe(true);
  expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Model" }).disabled).toBe(true);
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("uncertain");

  api.route(`POST ${files}`, { ...saved, status: 200 });
  await user.click(dialog.getByRole("button", { name: "Retry save" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const attempts = api.sent("POST", files).map(({ body }) => body as FormData);
  expect(attempts).toHaveLength(3);
  expect(new Set(attempts.map((body) => body.get("save_id"))).size).toBe(1);
  expect(attempts.map((body) => body.get("source_url"))).toEqual([listing, listing, listing]);
});

test("an invalid or oversized listing blocks transfer and can be removed for a local save", async () => {
  const { api, user, dialog, submit } = await addFile();
  const url = dialog.getByLabelText("Listing URL (optional)");
  const refused = [
    ["file:///clip", "listing_invalid"],
    ["https://user@example.org", "listing_invalid"],
    [`https://example.org/${"é".repeat(2048)}`, "listing_too_long"],
  ] as const;
  for (const [value, problem] of refused) {
    fireEvent.change(url, { target: { value } });
    expect(submit.disabled).toBe(true);
    expect(dialog.getByRole("alert").getAttribute("data-error")).toBe(problem);
  }
  expect(api.sent("POST", files)).toHaveLength(0);
  await user.clear(url);
  await user.click(submit);
  expect((nth(api.sent("POST", files), 0).body as FormData).has("source_url")).toBe(false);
});

test("a derived save keeps its selected input despite a legacy restriction on its ancestor", async () => {
  const permissions = { basis: "permission", uses: { remix: "restricted" }, in_scope: true };
  const reviewed = { ...base, revisions: [{ ...first, permissions }, second] };
  const { api, user, dialog, submit } = await addFile({ models, files: [reviewed, lid] });
  const input = await dialog.findByRole("checkbox", { name: "Base · clip.step, revision 2" });
  await user.click(input);
  expect(dialog.queryAllByText(/permission/i).length).toBe(0);
  await user.click(submit);
  const body = nth(api.sent("POST", files), 0).body as FormData;
  expect(JSON.parse(String(body.get("derivation"))).revision_ids).toEqual([second.id]);
});

test("a save from a parent with old scope metadata sends the exact parent", async () => {
  const permissions = { basis: "permission", uses: { remix: "allowed" }, in_scope: false };
  const reviewed = { ...base, revisions: [{ ...first, permissions }] };
  const { api, user } = show(<FileAction project={project} parent={{ revision: first, number: 1 }} />, {
    models,
    files: [reviewed],
  });
  await user.click(screen.getByRole("button", { name: /Save revision from/ }));
  const dialog = within(screen.getByRole("dialog"));
  await user.upload(dialog.getByLabelText("Project file"), new File(["edit"], "clip.step"));
  expect(dialog.queryAllByRole("alert").length).toBe(0);
  await user.click(dialog.getByRole("button", { name: "Save revision" }));
  expect((nth(api.sent("POST", files), 0).body as FormData).get("parent_revision_id")).toBe(first.id);
});

test("incomplete input history asks for a reload without sending the file", async () => {
  const converted = { ...original, derivation: { revision_ids: ["missing"] } };
  const { user, api, dialog, submit } = await addFile({ models, files: [{ ...plate, revisions: [converted] }] });
  const plateInput = await dialog.findByRole("checkbox", { name: /clip.3mf/ });
  await user.click(plateInput);
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("sources_missing");
  expect(submit.disabled).toBe(true);
  expect(api.sent("POST", files)).toHaveLength(0);
});

test("adding a file records the chosen model and exact input revisions, even across identical names", async () => {
  const { user, api, dialog, submit } = await addFile();
  const model = await dialog.findByRole<HTMLSelectElement>("combobox", { name: "Model" });
  expect(model.value).toBe("");
  await user.selectOptions(model, "Lid");
  expect(dialog.queryByRole("textbox", { name: "Tool" })).toBeNull();
  await user.click(dialog.getByRole("checkbox", { name: "Base · clip.step, revision 1" }));
  await user.click(dialog.getByRole("checkbox", { name: "Lid · clip.step, revision 1" }));
  await user.type(dialog.getByRole("textbox", { name: "Tool" }), "Slicer");
  await user.type(dialog.getByRole("textbox", { name: "Settings" }), "Fine{Enter}15% infill");
  await user.click(submit);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const body = nth(api.sent("POST", files), 0).body as FormData;
  expect(body.has("parent_revision_id")).toBe(false);
  expect(body.get("model_id")).toBe("lid");
  expect(JSON.parse(String(body.get("derivation")))).toEqual({
    revision_ids: ["base-1", "lid-1"],
    tool: "Slicer",
    settings: "Fine\n15% infill",
  });
});

test("a revision inherits the model and excludes its whole file, not other files with the same name", async () => {
  const { api, user } = show(<FileAction project={project} parent={{ revision: first, number: 1 }} />);
  await user.click(screen.getByRole("button", { name: /Save revision from/ }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(await dialog.findByRole("checkbox", { name: "Project files · clip.3mf, revision 1" }));
  expect(dialog.queryByRole("combobox")).toBeNull();
  expect(dialog.queryByRole("checkbox", { name: /Base/ })).toBeNull();
  await user.click(dialog.getByRole("checkbox", { name: /Lid/ }));
  await user.upload(dialog.getByLabelText("Project file"), new File(["edit"], "clip.step"));
  await user.click(dialog.getByRole("button", { name: "Save revision" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const body = nth(api.sent("POST", files), 0).body as FormData;
  expect(body.get("parent_revision_id")).toBe("base-1");
  expect(body.has("model_id")).toBe(false);
  expect(JSON.parse(String(body.get("derivation")))).toEqual({
    revision_ids: ["import", "lid-1"],
    tool: null,
    settings: null,
  });
});

test("clearing all inputs omits derivation and leaves the new file at project level", async () => {
  const { api, user, dialog, submit } = await addFile();
  const input = await dialog.findByRole("checkbox", { name: /revision 2/ });
  await user.click(input);
  await user.type(dialog.getByRole("textbox", { name: "Tool" }), "CAD");
  await user.click(input);
  await user.click(submit);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const body = nth(api.sent("POST", files), 0).body as FormData;
  expect(body.has("model_id")).toBe(false);
  expect(body.has("derivation")).toBe(false);
});

test("two histories with the same name in one model can be picked separately by revision ID", async () => {
  const { user, api, dialog, submit } = await addFile({ models, files: [base, { ...lid, model_id: "base" }] });
  const label = "Base · clip.step, revision 1";
  await user.click(await dialog.findByRole("checkbox", { name: `${label} · lid-1` }));
  expect(dialog.getByRole<HTMLInputElement>("checkbox", { name: `${label} · base-1` }).checked).toBe(false);
  await user.click(submit);
  const body = nth(api.sent("POST", files), 0).body as FormData;
  expect(JSON.parse(String(body.get("derivation"))).revision_ids).toEqual(["lid-1"]);
});

test.each([413, 422])("a definite %i rejection allows input corrections under a different save ID", async (status) => {
  const { user, api, dialog, submit } = await addFile();
  api.route(`POST ${files}`, { status, body: { error: "Check the selected inputs." } });
  const input = await dialog.findByRole<HTMLInputElement>("checkbox", { name: /revision 2/ });
  await user.click(input);
  await user.click(submit);
  await dialog.findByRole("alert");
  expect(input.disabled).toBe(false);
  await user.click(input);
  api.route(`POST ${files}`, saved);
  await user.click(submit);
  const [attempt, edited] = firstItems(
    api.sent("POST", files).map(({ body }) => body as FormData),
    2,
  );
  expect(edited.get("save_id")).not.toBe(attempt.get("save_id"));
  expect(edited.has("derivation")).toBe(false);
});

test.each([
  { problem: "network failure", reply: () => Promise.reject(new TypeError("offline")) },
  { problem: "denied access", reply: { status: 403 } },
])("a save retries with the same ID, model and inputs after $problem", async ({ reply }) => {
  const { api, user, dialog, submit } = await addFile();
  api.route(`POST ${files}`, reply);
  const model = await dialog.findByRole<HTMLSelectElement>("combobox", { name: "Model" });
  const input = dialog.getByRole<HTMLInputElement>("checkbox", { name: /revision 2/ });
  await user.selectOptions(model, "Base");
  await user.click(input);
  await user.click(submit);
  await dialog.findByRole("alert");
  const file = dialog.getByLabelText<HTMLInputElement>("Project file");
  await user.upload(file, new File(["other"], "other.gcode"));
  expect(file.files?.[0]?.name).toBe("clip.gcode");
  expect(file.disabled).toBe(true);
  expect(model.disabled).toBe(true);
  expect(input.disabled).toBe(true);
  expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Tool" }).disabled).toBe(true);
  api.route(`POST ${files}`, saved);
  await user.click(dialog.getByRole("button", { name: "Retry save" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const [attempt, retry] = firstItems(
    api.sent("POST", files).map(({ body }) => body as FormData),
    2,
  );
  expect(retry.get("save_id")).toBe(attempt.get("save_id"));
  expect(await (retry.get("file") as File).text()).toBe("slice");
  expect(retry.get("model_id")).toBe("base");
  expect(retry.get("derivation")).toBe(attempt.get("derivation"));
  expect(JSON.parse(String(retry.get("derivation"))).revision_ids).toEqual(["base-2"]);
});

test.each([
  ["Tool", 120, "tool_too_long"],
  ["Settings", 1024, "settings_too_long"],
] as const)("%s rejects overlong text but accepts the limit in Unicode characters", async (name, limit, problem) => {
  const { user, dialog, submit } = await addFile();
  await user.click(await dialog.findByRole("checkbox", { name: /revision 2/ }));
  const field = dialog.getByRole("textbox", { name });
  const text = "🛠".repeat(limit);
  fireEvent.input(field, { target: { value: `${text}!` } });
  expect(dialog.getByRole("alert").textContent).toContain(String(limit));
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe(problem);
  expect(submit.disabled).toBe(true);
  fireEvent.input(field, { target: { value: text } });
  expect(submit.disabled).toBe(false);
});

test("32 selected revisions block only further selections until one is cleared", async () => {
  const revisions = Array.from({ length: 33 }, (_, index) => ({ ...first, id: String(index) }));
  const { user, dialog } = await addFile({ models: [], files: [{ ...base, model_id: null, revisions }] });
  const inputs = await dialog.findAllByRole<HTMLInputElement>("checkbox");
  for (const input of inputs.slice(0, 32)) await user.click(input);
  expect(nth(inputs, 32).disabled).toBe(true);
  await user.click(nth(inputs, 0));
  expect(nth(inputs, 32).disabled).toBe(false);
});

const inputs = "/api/projects/library/clip/revisions/base-2/inputs";
const action = <RecordInputs project={project} revision={second} number={2} />;

async function openHistory() {
  const api = fakeApi({
    "GET /api/projects/library/clip": { body: project },
    [`GET ${files}`]: { body: history },
    [`POST ${files}`]: saved,
  });
  window.history.replaceState(null, "", "/projects/library/clip");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  await screen.findByRole("group", { name: "clip.step, revision 2" });
  return { api, user };
}

test("regrouping during an upload preserves the retry and its original revision ID", async () => {
  const { api, user } = await openHistory();
  const move = Promise.withResolvers<{ body: unknown }>();
  api.route(`PUT ${files}/bottom/model`, () => move.promise);
  const moved = { ...base, model_id: null };
  api.route(`GET ${files}`, { body: { models, files: [plate, moved, lid] } });
  const group = within(screen.getByRole("region", { name: "Base" }));
  await user.selectOptions(group.getByRole("combobox"), "Project files");
  await user.click(group.getByRole("button", { name: /Save revision from clip.step, revision 2/ }));
  const dialog = within(screen.getByRole("dialog"));
  await user.upload(dialog.getByLabelText("Project file"), new File(["edit"], "clip.step"));
  await user.click(dialog.getByRole("checkbox", { name: /Lid/ }));
  const upload = Promise.withResolvers<never>();
  api.route(`POST ${files}`, () => upload.promise);
  await user.click(dialog.getByRole("button", { name: "Save revision" }));
  await dialog.findByRole("status");
  move.resolve({ body: { file_id: "bottom", model_id: null } });
  await group.findByText("No files yet.");
  upload.reject(new TypeError("lost reply"));
  await screen.findByRole("alert");
  api.route(`POST ${files}`, saved);
  await user.click(screen.getByRole("button", { name: "Retry save" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const [attempt, retry] = firstItems(
    api.sent("POST", files).map(({ body }) => body as FormData),
    2,
  );
  expect(retry.get("save_id")).toBe(attempt.get("save_id"));
  expect(retry.get("parent_revision_id")).toBe("base-2");
  expect(JSON.parse(String(retry.get("derivation"))).revision_ids).toEqual(["lid-1"]);
});

test("recording inputs while a save refresh is pending still shows the saved file", async () => {
  const { api, user } = await openHistory();
  const refresh = Promise.withResolvers<{ body: unknown }>();
  api.route(`GET ${files}`, () => refresh.promise);
  await user.click(screen.getByRole("button", { name: "Add file" }));
  const add = within(screen.getByRole("dialog"));
  await user.upload(add.getByLabelText("Project file"), new File(["note"], "notes.txt"));
  await user.click(add.getByRole("button", { name: "Add file" }));
  await waitFor(() => expect(api.sent("GET", files)).toHaveLength(2));
  const derivation = { revision_ids: ["lid-1"], tool: null, settings: null };
  const note = { ...first, id: "saved", file_name: "notes.txt" };
  const updated = { ...base, revisions: [first, { ...second, derivation }] };
  const added = { ...base, id: "output", file_name: note.file_name, revisions: [note] };
  api.route(`GET ${files}`, { body: { models, files: [plate, updated, lid, added] } });
  api.route(`PUT ${inputs}`, { body: derivation });
  await user.click(screen.getByRole("button", { name: /Record inputs for clip.step, revision 2/ }));
  const record = within(screen.getByRole("dialog"));
  await user.click(record.getByRole("checkbox", { name: /Lid/ }));
  await user.click(record.getByRole("button", { name: "Record inputs" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  refresh.resolve({ body: history });
  expect(await screen.findByRole("heading", { name: "notes.txt" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Record inputs for clip.step, revision 2/ })).toBeNull();
});

test("a competing record stays visible with the actual inputs rather than dismissing as success", async () => {
  const { api, user } = await openHistory();
  const derivation = { revision_ids: ["import"], tool: "CAD editor", settings: null };
  const updated = { ...base, revisions: [first, { ...second, derivation }] };
  api.route(`GET ${files}`, { body: { models, files: [plate, updated, lid] } });
  api.route(`PUT ${inputs}`, { status: 409, body: { error: "Inputs already recorded." } });
  await user.click(screen.getByRole("button", { name: /Record inputs for clip.step, revision 2/ }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(dialog.getByRole("checkbox", { name: /Lid/ }));
  await user.click(dialog.getByRole("button", { name: "Record inputs" }));
  await screen.findByRole("link", { name: "Project files · clip.3mf, revision 1" });
  const conflict = within(screen.getByRole("dialog"));
  expect(conflict.getByRole("alert").getAttribute("data-error")).toBe("already_recorded");
  expect(conflict.getByText("Project files · clip.3mf, revision 1")).toBeTruthy();
  expect(conflict.getByText("CAD editor")).toBeTruthy();
  expect(conflict.queryByRole("checkbox")).toBeNull();
  await user.click(conflict.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("recording uses cached choices and replaces the action with confirmed inputs even if history goes offline", async () => {
  const api = fakeApi({
    "GET /api/projects/library/clip": { body: project },
    [`GET ${files}`]: { body: history },
    [`PUT ${inputs}`]: { body: { revision_ids: ["import"], tool: null, settings: null } },
  });
  window.history.replaceState(null, "", "/projects/library/clip");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  const target = within(await screen.findByRole("group", { name: "clip.step, revision 2" }));
  api.route(`GET ${files}`, { status: 503 });
  await user.click(target.getByRole("button", { name: /Record inputs/ }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(dialog.getByRole("checkbox", { name: /Project files/ }));
  expect(api.sent("GET", files)).toHaveLength(1);
  await user.click(dialog.getByRole("button", { name: "Record inputs" }));
  expect(await target.findByRole("link", { name: "Project files · clip.3mf, revision 1" })).toBeTruthy();
  expect(target.queryByRole("button", { name: /Record inputs/ })).toBeNull();
  expect(screen.getByRole("button", { name: /Record inputs for clip.3mf/ })).toBeTruthy();
});

async function openRecord(body: unknown = history) {
  const { api, user } = show(action, body);
  await user.click(screen.getByRole("button", { name: "Record inputs for clip.step, revision 2" }));
  const dialog = within(screen.getByRole("dialog", { name: "Record inputs" }));
  return { api, user, dialog, confirm: dialog.getByRole<HTMLButtonElement>("button", { name: "Record inputs" }) };
}

test("recording once confirms the target and sends other files' exact revisions only after confirmation", async () => {
  const { api, user, dialog, confirm } = await openRecord();
  const reply = Promise.withResolvers<{ body: unknown }>();
  api.route(`PUT ${inputs}`, () => reply.promise);
  expect(dialog.getByText(/clip.step, revision 2/)).toBeTruthy();
  expect(dialog.getByText(/cannot be changed/)).toBeTruthy();
  expect(confirm.disabled).toBe(true);
  await user.click(await dialog.findByRole("checkbox", { name: /Project files/ }));
  expect(dialog.queryByRole("checkbox", { name: /Base/ })).toBeNull();
  await user.click(dialog.getByRole("checkbox", { name: /Lid/ }));
  await user.type(dialog.getByRole("textbox", { name: "Settings" }), "Hole Ø 6 mm");
  expect(api.sent("PUT", inputs)).toHaveLength(0);
  await user.click(confirm);
  expect(await dialog.findByRole("status")).toBeTruthy();
  expect(confirm.disabled).toBe(true);
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true);
  const request = nth(api.sent("PUT", inputs), 0);
  expect(request.headers.get("Content-Type")).toBe("application/json");
  const derivation = { revision_ids: ["import", "lid-1"], tool: null, settings: "Hole Ø 6 mm" };
  expect(request.body).toEqual(derivation);
  reply.resolve({ body: derivation });
  await waitForElementToBeRemoved(() => screen.queryByRole("dialog"));
});

test("readers and revisions with recorded inputs have no write action", () => {
  const recorded = { ...second, derivation: { revision_ids: ["import"], tool: null, settings: null } };
  const reader = { ...project, can_move: false };
  show(
    <>
      <FileAction project={reader} />
      <RecordInputs project={reader} revision={first} number={1} />
      <RecordInputs project={project} revision={recorded} number={2} />
    </>,
  );
  expect(screen.queryByRole("button")).toBeNull();
});

test("without another file the dialog explains why inputs cannot be recorded", async () => {
  const { user, dialog, confirm } = await openRecord({ models, files: [base] });
  expect(await dialog.findByText(/no other files/i)).toBeTruthy();
  expect(confirm.disabled).toBe(true);
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test.each([
  { issue: "a cycle", reply: { status: 422, body: { error: "Cycle detected." } }, message: "Cycle detected." },
  { issue: "missing inputs", reply: { body: {} } },
  { issue: "an invalid tool", reply: { body: { revision_ids: ["lid-1"], tool: {}, settings: null } } },
  { issue: "a network error", reply: () => Promise.reject(new TypeError("offline")) },
])("unconfirmed inputs stay selected after $issue", async ({ reply, message }) => {
  const { api, user, dialog, confirm } = await openRecord();
  api.route(`PUT ${inputs}`, reply);
  const input = await dialog.findByRole<HTMLInputElement>("checkbox", { name: /Lid/ });
  await user.click(input);
  await user.click(confirm);
  expect((await dialog.findByRole("alert")).textContent).toContain(message ?? "Could not record inputs");
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("record_failed");
  expect(input.checked).toBe(true);
  expect(confirm.disabled).toBe(false);
});
