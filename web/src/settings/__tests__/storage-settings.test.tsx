import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { settings as discover, settingsPath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";

const path = "/api/projects/storage/settings";
const bundled = {
  id: "local",
  name: "Workshop Library",
  kind: "bundled",
  available: true,
  is_default: true,
  in_use: true,
  external: null,
  root: null,
};
const folder = {
  ...bundled,
  id: "files",
  name: "Design Archive",
  kind: "filesystem",
  root: "NAS mount",
  is_default: false,
  in_use: false,
};
const destination = { endpoint: null, bucket: "workshop-files", region: "us-east-1" };
const credentials = { access_key_id: "example-id", secret_access_key: "example-secret" };
const external = {
  ...bundled,
  id: "cloud",
  name: "Offsite Storage",
  kind: "external",
  external: destination,
  available: false,
  is_default: false,
};
const settings = {
  revision: "initial",
  can_add_s3: true,
  roots: ["Server disk", "NAS mount"],
  locations: [bundled],
};

async function openSettings() {
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const projects = within(await screen.findByRole("region", { name: "Library" }));
  const storage = within(await projects.findByRole("region", { name: "Storage locations" }));
  const row = (name: string) => within(storage.getByRole("group", { name }));
  return { user, projects, storage, row };
}

test("only connected alternatives can become the workshop default, even after imports", async () => {
  const current = { ...settings, roots: [], locations: [bundled, folder, external] };
  const api = fakeApi({
    [`GET ${settingsPath}`]: { status: 403 },
    [`GET ${path}`]: { body: current },
    [`PUT ${path}`]: {
      body: {
        ...current,
        revision: "changed",
        locations: [{ ...bundled, is_default: false }, { ...folder, is_default: true }, external],
      },
    },
  });
  const { user, storage, row } = await openSettings();
  expect(await storage.findByText(/new projects.*won’t move existing files/i)).toBeTruthy();
  expect(row(bundled.name).getByText(/RustFS/)).toBeTruthy();
  expect(row(bundled.name).getByText("Default")).toBeTruthy();
  expect(row(bundled.name).queryByRole("button", { name: "Make default" })).toBeNull();
  expect(row(external.name).getByText(/S3-compatible/)).toBeTruthy();
  expect(row(external.name).getByText("Unavailable")).toBeTruthy();
  expect(row(external.name).queryByRole("button", { name: "Make default" })).toBeNull();
  expect(row(folder.name).getByText(/Filesystem.*NAS mount/)).toBeTruthy();
  expect(row(folder.name).getByText("Connected")).toBeTruthy();
  await user.click(row(folder.name).getByRole("button", { name: "Make default" }));
  expect(await row(folder.name).findByText("Default")).toBeTruthy();
  expect(row(bundled.name).getByRole("button", { name: "Make default" })).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({ action: "make_default", id: "files", revision: "initial" });
});

test("a malformed save or unavailable destination never changes the displayed default", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: { ...settings, locations: [bundled, folder] } },
    [`PUT ${path}`]: { body: { ...settings, locations: [{ ...folder, in_use: undefined }] } },
  });
  const { user, storage, row } = await openSettings();
  const change = await storage.findByRole("button", { name: "Make default" });
  await user.click(change);
  expect((await storage.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(row(bundled.name).getByText("Default")).toBeTruthy();
  api.route(`PUT ${path}`, { status: 422, body: { error: "private upstream message" } });
  await user.click(change);
  expect((await storage.findByRole("alert")).getAttribute("data-error")).toBe("make_default_invalid");
  expect(storage.queryByText(/private upstream/i)).toBeNull();
  expect(row(bundled.name).getByText("Default")).toBeTruthy();
});

test("an empty workshop explains how to enable storage when no locations can be added", async () => {
  fakeApi({ [`GET ${path}`]: { body: { ...settings, roots: [], can_add_s3: false, locations: [] } } });
  const { storage } = await openSettings();
  expect(storage.getByText(/no storage locations.*operator/i)).toBeTruthy();
  expect(storage.queryByRole("button", { name: "Add location" })).toBeNull();
});

test.each([
  ["server error", { status: 500 }],
  ["invalid root", { body: { ...settings, roots: [null] } }],
  ["missing locations", { body: { ...settings, locations: null } }],
  ["unknown kind", { body: { ...settings, locations: [{ ...folder, kind: "other" }] } }],
  ["invalid folder", { body: { ...settings, locations: [{ ...folder, root: 42 }] } }],
  [
    "missing endpoint",
    { body: { ...settings, locations: [{ ...external, external: { ...destination, endpoint: undefined } }] } },
  ],
] as const)("storage reads can be retried without hiding Discover: %s", async (_, reply) => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { body: discover }, [`GET ${path}`]: reply });
  const { user, projects, storage } = await openSettings();
  expect(await storage.findByText("Could not load storage settings.")).toBeTruthy();
  expect(storage.queryByRole("button", { name: "Add location" })).toBeNull();
  expect(projects.getByRole("group", { name: "Brave Search" })).toBeTruthy();
  api.route(`GET ${path}`, { body: settings });
  await user.click(storage.getByRole("button", { name: "Retry storage settings" }));
  expect(await storage.findByText(bundled.name)).toBeTruthy();
});

type Page = Awaited<ReturnType<typeof openSettings>>;

async function add({ storage, user }: Page) {
  await user.click(await storage.findByRole("button", { name: "Add location" }));
  return within(await storage.findByRole("dialog", { name: "Connect a storage location" }));
}

async function enterCredentials({ user, storage }: Page) {
  await user.type(storage.getByLabelText("Access key ID"), credentials.access_key_id);
  expect(storage.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  await user.type(storage.getByLabelText("Secret access key"), credentials.secret_access_key);
}

test("adds only a named server folder without S3 permission, then uses the new revision and remaining roots", async () => {
  const added = {
    ...settings,
    can_add_s3: false,
    revision: "added",
    locations: [bundled, folder],
    roots: ["Server disk"],
  };
  const api = fakeApi({
    [`GET ${path}`]: { body: { ...settings, can_add_s3: false } },
    [`PUT ${path}`]: { body: added },
  });
  const page = await openSettings();
  const { user, row, storage } = page;
  const dialog = await add(page);
  expect(dialog.queryByRole("button", { name: "S3-compatible" })).toBeNull();
  expect(dialog.queryByLabelText("Access key ID")).toBeNull();
  const root = dialog.getByRole("combobox", { name: "Server folder" });
  expect(
    within(root)
      .getAllByRole("option")
      .map((option) => option.textContent),
  ).toEqual(["Server disk", "NAS mount"]);
  expect(dialog.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  await user.selectOptions(root, "NAS mount");
  await user.type(dialog.getByLabelText("Name"), " Design Archive ");
  await user.click(dialog.getByRole("button", { name: "Test and save" }));
  expect(await storage.findByText("Design Archive")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({
    action: "add_filesystem",
    revision: "initial",
    name: "Design Archive",
    root: "NAS mount",
  });
  expect(row(bundled.name).getByText("Default")).toBeTruthy();
  expect((await add(page)).queryByRole("option", { name: "NAS mount" })).toBeNull();
  await user.click(storage.getByRole("button", { name: "Cancel" }));
  api.route(`PUT ${path}`, {
    body: {
      ...added,
      locations: [
        { ...folder, is_default: true },
        { ...bundled, is_default: false },
      ],
    },
  });
  await user.click(row(folder.name).getByRole("button", { name: "Make default" }));
  expect(await row(folder.name).findByText("Default")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 1).body).toEqual({ action: "make_default", revision: "added", id: "files" });
});

test("an inaccessible server folder keeps its draft and shows no private path", async () => {
  const reply = Promise.withResolvers<{ status: number; body: { error: string } }>();
  fakeApi({
    [`GET ${path}`]: { body: settings },
    [`PUT ${path}`]: () => reply.promise,
  });
  const page = await openSettings();
  const dialog = await add(page);
  const { user } = page;
  await user.type(dialog.getByLabelText("Name"), "Archive");
  const save = dialog.getByRole("button", { name: "Test and save" });
  await user.click(save);
  expect(await dialog.findByRole("status")).toBeTruthy();
  expect(save).toHaveProperty("disabled", true);
  expect(dialog.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true);
  reply.resolve({ status: 422, body: { error: "No access to /private/archive" } });
  const problem = await dialog.findByRole("alert");
  expect(problem.getAttribute("data-error")).toBe("add_filesystem_invalid");
  expect(problem.textContent).not.toMatch(/private/); // allow-text-assert: proves the server's private path is absent
  expect(dialog.getByLabelText("Name")).toHaveProperty("value", "Archive");
  expect(save).toHaveProperty("disabled", false);
});

test("adds an S3 bucket after imports without keeping credentials in Settings or affecting Discover", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: settings },
    [`PUT ${path}`]: {
      body: { ...settings, revision: "added", locations: [bundled, { ...external, available: true }] },
    },
  });
  const page = await openSettings();
  const { user, projects, storage } = page;
  const dialog = await add(page);
  expect(dialog.getByRole("button", { name: "Filesystem", pressed: true })).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "S3-compatible" }));
  expect(dialog.queryByLabelText("Server folder")).toBeNull();
  expect(dialog.getByLabelText(/endpoint/i)).toHaveProperty("value", "");
  expect(dialog.getByLabelText("Region")).toHaveProperty("value", "us-east-1");
  expect(dialog.getByLabelText("Access key ID")).toHaveProperty("type", "password");
  expect(dialog.getByLabelText("Secret access key")).toHaveProperty("type", "password");
  expect(dialog.getByText(/encrypted.*never shown/i)).toBeTruthy();
  await user.type(dialog.getByLabelText("Name"), "Offsite Storage");
  await user.type(dialog.getByLabelText("Bucket"), " workshop-files ");
  await enterCredentials(page);
  await user.click(dialog.getByRole("button", { name: "Test and save" }));
  expect(await storage.findByText(external.name)).toBeTruthy();
  expect(storage.queryByRole("dialog")).toBeNull();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({
    action: "add_s3",
    name: "Offsite Storage",
    revision: "initial",
    ...destination,
    ...credentials,
  });
  expect(projects.getByRole("group", { name: "Brave Search" })).toBeTruthy();
  expect(window.location.pathname).toBe("/settings");
  expect(api.navigations()).toEqual([]);
  expect(localStorage.length).toBe(0);
  expect(sessionStorage.length).toBe(0);
  await user.click((await add(page)).getByRole("button", { name: "S3-compatible" }));
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("a failed access test keeps the draft for correction without echoing secrets; switching type clears keys", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: settings },
    [`PUT ${path}`]: { status: 422, body: { error: "Refused example-id / example-secret" } },
  });
  const page = await openSettings();
  const { user } = page;
  const dialog = await add(page);
  await user.click(dialog.getByRole("button", { name: "S3-compatible" }));
  await user.type(dialog.getByLabelText("Name"), "Cloud");
  await user.type(dialog.getByLabelText(/endpoint/i), "https://s3.example.invalid");
  await user.type(dialog.getByLabelText("Bucket"), "workshop-files");
  await user.clear(dialog.getByLabelText("Region"));
  await user.type(dialog.getByLabelText("Region"), "eu-west-1");
  await enterCredentials(page);
  await user.click(dialog.getByRole("button", { name: "Test and save" }));
  const alert = await dialog.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("add_s3_invalid");
  expect(alert.textContent).not.toMatch(/example-id|example-secret/); // allow-text-assert: proves the credentials are absent
  expect(dialog.getByLabelText("Bucket")).toHaveProperty("value", "workshop-files");
  expect(dialog.getByLabelText("Access key ID")).toHaveProperty("value", credentials.access_key_id);
  expect(dialog.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  expect(nth(api.sent("PUT", path), 0).body).toMatchObject({
    endpoint: "https://s3.example.invalid",
    region: "eu-west-1",
  });
  await user.click(dialog.getByRole("button", { name: "S3-compatible" }));
  expect(dialog.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  await user.click(dialog.getByRole("button", { name: "Filesystem" }));
  expect(dialog.queryByRole("alert")).toBeNull();
  expect(dialog.getByLabelText("Name")).toHaveProperty("value", "Cloud");
  await user.click(dialog.getByRole("button", { name: "S3-compatible" }));
  expect(dialog.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(dialog.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("a conflict locks writes until a successful reload discards the draft and refreshes permissions", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: { ...settings, roots: [] } },
    [`PUT ${path}`]: { status: 409, body: { error: "private upstream details" } },
  });
  const page = await openSettings();
  const { user, storage } = page;
  const dialog = await add(page);
  expect(dialog.queryByLabelText("Server folder")).toBeNull();
  await user.type(dialog.getByLabelText("Name"), "Cloud");
  await user.type(dialog.getByLabelText("Bucket"), "workshop-files");
  await enterCredentials(page);
  await user.click(dialog.getByRole("button", { name: "Test and save" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("conflict");
  expect(dialog.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  api.route(`GET ${path}`, { status: 500 });
  await user.click(dialog.getByRole("button", { name: "Reload storage settings" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("reload_failed");
  expect(dialog.getByLabelText("Access key ID")).toHaveProperty("value", credentials.access_key_id);
  expect(dialog.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  api.route(`GET ${path}`, { body: { ...settings, roots: [], can_add_s3: false, locations: [bundled, folder] } });
  await user.click(dialog.getByRole("button", { name: "Reload storage settings" }));
  expect(await storage.findByText(folder.name)).toBeTruthy();
  expect(storage.queryByRole("dialog")).toBeNull();
  expect(storage.queryByRole("button", { name: "Add location" })).toBeNull();
  expect(storage.queryByLabelText("Secret access key")).toBeNull();
});

async function manage({ user, storage, row }: Page, name: string) {
  await user.click(row(name).getByRole("button", { name: "Manage" }));
  return within(await storage.findByRole("dialog", { name: `Manage ${name}` }));
}

test.each(["bundled", "managed"])("%s locations allow rename but not removal or credential changes", async (kind) => {
  const protectedLocation = { ...bundled, kind, is_default: false, in_use: false };
  const current = { ...settings, locations: [protectedLocation, { ...folder, is_default: true }] };
  const api = fakeApi({
    [`GET ${path}`]: { body: current },
    [`PUT ${path}`]: {
      body: {
        ...current,
        revision: "renamed",
        locations: [{ ...protectedLocation, name: "Studio" }, current.locations[1]],
      },
    },
  });
  const page = await openSettings();
  const dialog = await manage(page, bundled.name);
  expect(dialog.queryByRole("button", { name: "Remove location" })).toBeNull();
  expect(dialog.queryByLabelText("Access key ID")).toBeNull();
  expect(dialog.queryByRole("button", { name: "Test and save" })).toBeNull();
  expect(dialog.getByText(/deployment/i)).toBeTruthy();
  const rename = dialog.getByRole("button", { name: "Rename" });
  const field = dialog.getByLabelText("Name");
  expect(rename).toHaveProperty("disabled", true);
  await page.user.clear(field);
  await page.user.type(field, " Studio ");
  await page.user.click(rename);
  expect(await page.storage.findByText("Studio")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({
    action: "rename",
    id: "local",
    name: "Studio",
    revision: "initial",
  });
});

test("replace both keys on an unavailable, in-use S3 location without changing its destination", async () => {
  const current = { ...settings, locations: [bundled, external] };
  const api = fakeApi({
    [`GET ${path}`]: { body: current },
    [`PUT ${path}`]: {
      body: { ...current, revision: "rotated", locations: [bundled, { ...external, available: true }] },
    },
  });
  const page = await openSettings();
  const { user, row, storage } = page;
  await user.click(row(external.name).getByRole("button", { name: "Test connection" }));
  const dialog = within(storage.getByRole("dialog"));
  expect(dialog.getByText(/both.*keys/i)).toBeTruthy();
  expect(dialog.getByLabelText(/endpoint/i)).toHaveProperty("readOnly", true);
  expect(dialog.getByLabelText("Bucket")).toHaveProperty("readOnly", true);
  expect(dialog.getByLabelText("Bucket")).toHaveProperty("value", "workshop-files");
  expect(dialog.getByLabelText("Region")).toHaveProperty("readOnly", true);
  expect(dialog.queryByRole("button", { name: "Remove location" })).toBeNull();
  expect(dialog.getByText(/move.*projects.*transfers/i)).toBeTruthy();
  await enterCredentials(page);
  await user.click(dialog.getByRole("button", { name: "Test and save" }));
  expect(await row(external.name).findByText("Connected")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({
    action: "rotate",
    id: "cloud",
    revision: "initial",
    ...credentials,
  });
  const reopened = await manage(page, external.name);
  expect(reopened.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(reopened.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("without a storage key an external default cannot rotate or be removed", async () => {
  fakeApi({
    [`GET ${path}`]: {
      body: {
        ...settings,
        roots: [],
        can_add_s3: false,
        locations: [{ ...external, is_default: true, in_use: false }],
      },
    },
  });
  const page = await openSettings();
  expect(page.row(external.name).queryByRole("button", { name: "Test connection" })).toBeNull();
  const dialog = await manage(page, external.name);
  expect(dialog.queryByLabelText("Access key ID")).toBeNull();
  expect(dialog.queryByRole("button", { name: "Remove location" })).toBeNull();
  expect(dialog.getByText(/another default/i)).toBeTruthy();
  expect(dialog.getByText(/encryption/i)).toBeTruthy();
});

test("an unavailable bucket cannot be tested without credential encryption", async () => {
  fakeApi({ [`GET ${path}`]: { body: { ...settings, can_add_s3: false, locations: [bundled, external] } } });
  const { row } = await openSettings();
  const bucket = row(external.name);
  expect(bucket.getByText("Unavailable")).toBeTruthy();
  expect(bucket.getAllByRole("button").map((button) => button.textContent)).toEqual(["Manage"]);
});

test("a default server folder still in use explains both steps needed for removal", async () => {
  const current = { ...folder, is_default: true, in_use: true };
  fakeApi({ [`GET ${path}`]: { body: { ...settings, locations: [current] } } });
  const dialog = await manage(await openSettings(), folder.name);
  expect(dialog.getByText(/another default/i)).toBeTruthy();
  expect(dialog.getByText(/move.*projects.*transfers/i)).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Remove location" })).toBeNull();
});

test.each([folder, { ...external, in_use: false }])(
  "removing unused $kind storage requires confirmation",
  async (target) => {
    const api = fakeApi({
      [`GET ${path}`]: { body: { ...settings, roots: [], locations: [bundled, target] } },
      [`PUT ${path}`]: { body: { ...settings, revision: "removed" } },
    });
    const page = await openSettings();
    const { user, storage } = page;
    const dialog = await manage(page, target.name);
    expect(dialog.queryByLabelText("Server folder")).toBeNull();
    expect(document.activeElement === dialog.getByRole("heading", { name: `Manage ${target.name}` })).toBe(true);
    await user.click(dialog.getByRole("button", { name: "Remove location" }));
    expect(document.activeElement === dialog.getByRole("heading", { name: `Remove ${target.name}` })).toBe(true);
    await user.click(storage.getByRole("button", { name: "Cancel" }));
    expect(document.activeElement === page.row(target.name).getByRole("button", { name: "Manage" })).toBe(true);
    expect(api.sent("PUT", path)).toEqual([]);
    const reopened = await manage(page, target.name);
    await user.click(reopened.getByRole("button", { name: "Remove location" }));
    await user.click(storage.getByRole("button", { name: "Remove" }));
    expect(await storage.findByText("Storage settings saved.")).toBeTruthy();
    expect(storage.queryByText(target.name)).toBeNull();
    expect(document.activeElement === storage.getByRole("heading", { name: "Storage locations" })).toBe(true);
    expect(nth(api.sent("PUT", path), 0).body).toEqual({ action: "remove", id: target.id, revision: "initial" });
  },
);

test("a location that becomes busy cannot be removed after reloading the conflict", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: { ...settings, roots: [], locations: [bundled, folder] } },
    [`PUT ${path}`]: { status: 409 },
  });
  const page = await openSettings();
  const { user, storage } = page;
  const dialog = await manage(page, folder.name);
  await user.click(dialog.getByRole("button", { name: "Remove location" }));
  await user.click(storage.getByRole("button", { name: "Remove" }));
  expect((await storage.findByRole("alert")).getAttribute("data-error")).toBe("conflict");
  api.route(`GET ${path}`, { body: { ...settings, roots: [], locations: [bundled, { ...folder, in_use: true }] } });
  await user.click(storage.getByRole("button", { name: "Reload storage settings" }));
  expect((await manage(page, folder.name)).queryByRole("button", { name: "Remove location" })).toBeNull();
});
