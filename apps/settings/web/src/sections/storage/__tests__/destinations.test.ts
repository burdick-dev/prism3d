import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import {
  bucket,
  cleanup,
  click,
  data,
  enter,
  failed,
  local,
  member,
  mount,
  open,
  path,
  pick,
  state,
  submit,
} from "./fixture";

afterEach(cleanup);

test("a Member gets only the notice, never an Admin read or editor", async () => {
  const { api } = open(data, { session: member });
  await state("member");
  expect(api.sent("GET", path)).toEqual([]);
  expect(screen.queryAllByRole("button")).toEqual([]);
});

test("a hidden category defers the read; leaving Settings cancels it", async () => {
  const { element, settings, api } = open(data, { visible: false });
  const pending = Promise.withResolvers<{ body: unknown }>();
  const request = Promise.withResolvers<AbortSignal | undefined | null>();
  api.route(`GET ${path}`, (_, init) => {
    request.resolve(init?.signal);
    return pending.promise;
  });
  await element.updateComplete;
  expect(api.sent("GET", path)).toEqual([]);
  element.settings = { ...settings, visible: true };
  const signal = await request.promise;
  await screen.findByRole("status");
  element.remove();
  expect(signal?.aborted).toBe(true);
  pending.resolve({ body: data });
});

test("a refusal during a delayed edit cannot reach a replacement Member session", async () => {
  const { element, settings, api, runtime } = open();
  const delayed = Promise.withResolvers<{ status: number }>();
  api.route(`PUT ${path}`, () => delayed.promise);
  await click(local.name);
  await click("Rename");
  await submit("Save name");
  await state("saving");
  runtime.setSession(member);
  element.settings = { ...settings, session: member };
  delayed.resolve({ status: 403 });
  await state("member");
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(api.sent("GET", path)).toHaveLength(1);
});

test("empty standalone storage has no project default or configuration the operator did not allow", async () => {
  const { api } = open(
    { locations: [], policies: [], roots: [], can_add_s3: false },
    { installed: [{ id: "printers", settingsSections: [] }] },
  );
  await click("Check all");
  await state("checked");
  expect(api.sent("GET", path)).toEqual([]);
  expect(screen.queryByRole("button", { name: "New projects" })).toBeNull();
  await click("Add destination");
  await screen.findByRole("button", { name: "Cancel" });
  expect(screen.queryByRole("button", { name: "Approved mount" })).toBeNull();
  expect(screen.queryByRole("button", { name: "S3-compatible bucket" })).toBeNull();
});

test("mount setup retains the approved choice and name after a failed check, then reloads the actual result", async () => {
  const { api, writes } = open();
  api.route(`PUT ${path}`, { status: 422 });
  await click("Add destination");
  await click("Approved mount");
  await submit("Check and save");
  await failed("required");
  expect(document.activeElement).toBe(screen.getByLabelText("Name"));
  enter("Name", " Media ");
  pick("Folder", "media");
  await submit("Check and save");
  await failed("invalid");
  expect(document.activeElement).toBe(screen.getByRole("alert"));
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Folder" }).value).toBe("media");
  api.route(`PUT ${path}`, { status: 204 });
  api.route(`GET ${path}`, { body: { ...data, locations: [{ ...mount, name: "Media" }] } });
  await submit("Check and save");
  await screen.findByRole("button", { name: "Media" });
  expect(writes()).toEqual(Array(2).fill({ action: "add_filesystem", name: "Media", root: "media" }));
});

test.each(["https://objects.example.test", ""])(
  "S3 verifies both keys with endpoint %s; a rejected response never exposes secrets",
  async (endpoint) => {
    const { api, writes } = open();
    await click("Add destination");
    await click("S3-compatible bucket");
    await screen.findByLabelText("Name");
    enter("Name", "New");
    enter("Endpoint", "https://user:unsafe@example.test");
    enter("Region", "us-west-1");
    enter("Bucket", "private");
    enter("Access key ID", " fixture ");
    enter("Secret key", " test-secret ");
    await submit("Test and save");
    await failed("endpoint");
    expect(writes()).toEqual([]);
    enter("Endpoint", endpoint);
    api.route(`PUT ${path}`, { status: 422, body: { error: "test-secret" } });
    await submit("Test and save");
    await failed("invalid");
    expect(screen.getByLabelText<HTMLInputElement>("Secret key").value).toBe("");
    expect(screen.getByLabelText<HTMLInputElement>("Access key ID").value).toBe("");
    expect(document.body.textContent).not.toContain("test-secret"); // allow-text-assert: no reflected credential
    expect(writes()).toEqual([
      {
        action: "add_s3",
        name: "New",
        endpoint: endpoint || null,
        region: "us-west-1",
        bucket: "private",
        access_key_id: " fixture ",
        secret_access_key: " test-secret ",
      },
    ]);
  },
);

test("rotation does not expose saved credentials or retain rejected keys, and double submission never resends them", async () => {
  const { api, writes } = open({
    ...data,
    locations: [{ ...bucket, secret_access_key: "private-key", endpoint: "hidden.example.test" }],
  });
  await click(bucket.name);
  await click("Replace credentials");
  const key = await screen.findByLabelText<HTMLInputElement>("New secret key");
  expect(key.value).toBe("");
  expect(key.type).toBe("password");
  expect(document.body.textContent).not.toContain("private-key"); // allow-text-assert: saved secrets stay private
  expect(document.body.textContent).not.toContain("hidden.example.test"); // allow-text-assert: no private endpoint
  enter("New access key ID", "old");
  enter("New secret key", "old-secret");
  api.route(`PUT ${path}`, { status: 422 });
  await submit("Test and save");
  await failed("invalid");
  expect(key.value).toBe("");
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`PUT ${path}`, () => pending.promise);
  enter("New access key ID", "new");
  enter("New secret key", "new-secret");
  await submit("Test and save");
  await state("saving");
  await submit("Test and save");
  expect(key.value).toBe("");
  pending.resolve({ status: 204 });
  await state("saved");
  expect(writes()).toEqual([
    { action: "rotate", id: bucket.id, revision: "b", access_key_id: "old", secret_access_key: "old-secret" },
    { action: "rotate", id: bucket.id, revision: "b", access_key_id: "new", secret_access_key: "new-secret" },
  ]);
  expect(screen.queryByLabelText("New secret key")).toBeNull();
});

test("Escape clears credentials and restores focus to each initiating control", async () => {
  const { writes } = open();
  await click(bucket.name);
  await click("Replace credentials");
  const input = await screen.findByLabelText<HTMLInputElement>("New secret key");
  enter("New secret key", "draft");
  fireEvent.keyDown(input, { key: "Escape" });
  const replace = await screen.findByRole("button", { name: "Replace credentials" });
  expect(document.activeElement).toBe(replace);
  expect(input.value).toBe("");
  await click("Destinations");
  const origin = await screen.findByRole("button", { name: bucket.name });
  expect(document.activeElement).toBe(origin);
  expect(writes()).toEqual([]);
});

test.each([409, 503])("after a %i rename, reconcile before editing again, with no automatic replay", async (status) => {
  const { api, writes } = open();
  api.route(`PUT ${path}`, { status });
  await click(local.name);
  await click("Rename");
  await screen.findByLabelText("Name");
  enter("Name", "new name");
  await submit("Save name");
  await failed(status === 409 ? "conflict" : "unconfirmed");
  fireEvent.keyDown(screen.getByRole("alert"), { key: "Escape" });
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(api.sent("GET", path)).toHaveLength(1);
  api.route(`GET ${path}`, { body: { ...data, locations: [{ ...local, revision: "v2", name: "Changed" }] } });
  await click("Reload");
  await click("Changed");
  await click("Rename");
  api.route(`PUT ${path}`, { status: 204 });
  await submit("Save name");
  await state("saved");
  expect(writes()).toEqual([
    { action: "rename", name: "new name", id: local.id, revision: "a" },
    { action: "rename", name: "Changed", id: local.id, revision: "v2" },
  ]);
});

test.each([true, false])("removal is confirmed and bound to the right revision with Projects: %p", async (projects) => {
  const { writes } = projects
    ? open()
    : open({ ...data, projects: null }, { installed: [], ingressPath: "/api/hassio_ingress/demo" });
  await click(local.name);
  await screen.findByRole("button", { name: "Rename" });
  expect(screen.queryByRole("button", { name: "Remove destination" })).toBeNull();
  await click("Destinations");
  await click(bucket.name);
  await click("Remove destination");
  await click("Cancel");
  await click("Remove destination");
  expect(writes()).toEqual([]);
  await click("Remove");
  await state("saved");
  expect(writes()).toEqual([{ action: "remove", id: bucket.id, revision: projects ? "projects-2" : "b" }]);
});

test("in-use destinations cannot be force removed", async () => {
  const { api } = open();
  await click(bucket.name);
  await click("Remove destination");
  api.route(`PUT ${path}`, { status: 409 });
  await click("Remove");
  await failed("conflict");
  expect(screen.queryByRole("button", { name: "Remove" })).toBeNull();
});

test("a successful save followed by an outage only retries the read, not the edit", async () => {
  const { api, writes } = open();
  await click(local.name);
  await click("Rename");
  await screen.findByLabelText("Name");
  enter("Name", "Updated");
  api.route(`GET ${path}`, { status: 503 });
  await submit("Save name");
  await failed("read_failed");
  expect(document.activeElement).toBe(screen.getByRole("alert"));
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Rename" }).disabled).toBe(true);
  api.route(`GET ${path}`, { body: { ...data, locations: [{ ...local, name: "Updated" }] } });
  await click("Retry");
  await screen.findByRole("region", { name: "Updated" });
  expect(writes()).toHaveLength(1);
});

test("a lost ingress read removes the previous results without requesting local sign-in", async () => {
  const prefix = "/api/hassio_ingress/example";
  const { api } = open(data, { ingressPath: prefix });
  await click(local.name);
  api.route(`GET ${prefix}${path}`, { status: 401 });
  await click("Check again");
  await failed("denied");
  expect(api.navigations()).toEqual([]);
  expect(screen.queryByRole("region", { name: local.name })).toBeNull();
});

test("unavailable and substituted locations require recovery and rechecking before editing limits", async () => {
  const { api } = open();
  await click(mount.name);
  await screen.findByRole("region", { name: "Recovery" });
  expect(screen.queryByRole("button", { name: "Edit quota" })).toBeNull();
  api.route(`GET ${path}`, { body: { ...data, locations: [{ ...mount, health: "wrong_root" }] } });
  await click("Check again");
  await waitFor(() =>
    expect(screen.getAllByRole("status").some((item) => item.dataset["health"] === "wrong_root")).toBe(true),
  );
  api.route(`GET ${path}`, { body: { ...data, locations: [{ ...local, id: mount.id }] } });
  await click("Check again");
  await screen.findByRole("button", { name: "Edit quota" });
  expect(screen.queryByRole("region", { name: "Recovery" })).toBeNull();
  await click("Destinations");
  await click("Move status");
  await screen.findByRole("region", { name: "Recovery" });
});

test("move status distinguishes incomplete copies from switches and refreshes the workshop totals", async () => {
  const transfers = { pending: 4, switched: 0, readers: 12 };
  const project_moves = { waiting: 2, admitted: 1, blocked: 3, incomplete: 5, switched: 6 };
  const { api } = open({ ...data, transfers, project_moves });
  await click("Move status");
  const region = await screen.findByRole("region", { name: "Move status" });
  const counts = (group: string) => region.querySelector(`[data-moves=${group}]`)?.textContent?.match(/\d+/g);
  expect(counts("projects")).toEqual(["2", "1", "3", "5", "6"]);
  expect(counts("objects")).toEqual(["4", "0"]);
  expect(counts("readers")).toEqual(["12"]);
  api.route(`GET ${path}`, { body: { ...data, transfers: { pending: 3, switched: 1, readers: 0 } } });
  await click("Check again");
  await waitFor(() => expect(counts("objects")).toEqual(["3", "1"]));
  expect(counts("readers")).toEqual(["0"]);
  expect(counts("projects")).toBeUndefined();
});

test.each([401, 403])("on %i during an edit no cached data or operations remain", async (status) => {
  const { api } = open();
  api.route(`PUT ${path}`, { status });
  await click(local.name);
  await click("Rename");
  await submit("Save name");
  await failed("denied");
  expect(screen.queryAllByRole("button")).toEqual([]);
  expect(screen.queryByLabelText("Name")).toBeNull();
});

test("a check outage retains disabled readings but an access failure hides them", async () => {
  const { api } = open();
  await click(local.name);
  api.route(`GET ${path}`, { status: 503 });
  await click("Check again");
  await failed("read_failed");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Rename" }).disabled).toBe(true);
  api.route(`GET ${path}`, { status: 403 });
  await click("Retry");
  await failed("denied");
  expect(screen.queryByRole("region", { name: local.name })).toBeNull();
});

test.each([
  { roots: ["/private"] },
  { locations: [{ ...local, capacity: { ...local.capacity, free_bytes: 5 } }] },
  { policies: [{ ...data.policies[0], transition: {} }] },
])("invalid storage data is rejected before display and a later read can recover", async (invalid) => {
  const { api } = open({ ...data, ...invalid });
  await failed("read_failed");
  api.route(`GET ${path}`, { body: data });
  await click("Retry");
  await screen.findByRole("button", { name: local.name });
});
