import { afterEach, expect, test } from "bun:test";
import { waitFor, within } from "@testing-library/dom";
import {
  add,
  bundled,
  cleanup,
  credentials,
  enterCredentials,
  external,
  fill,
  folder,
  manage,
  mountStorage,
  settings,
  storageRegion,
  submit,
} from "./storage-fixture";

afterEach(cleanup);

test("a failed S3 test preserves credentials without echoing them, and changing type clears them", async () => {
  const { calls } = mountStorage(
    () => Response.json(settings),
    () => Response.json({ error: `${credentials.access_key_id} / ${credentials.secret_access_key}` }, { status: 422 }),
  );
  const drawer = await add(await storageRegion());
  drawer.getByRole("button", { name: "S3-compatible" }).click();
  await drawer.findByLabelText("Access key ID");
  fill(drawer, "Name", "Cloud");
  fill(drawer, "Endpoint (optional)", "https://s3.example.invalid");
  fill(drawer, "Bucket", "workshop-files");
  fill(drawer, "Region", "eu-west-1");
  enterCredentials(drawer);
  await submit(drawer);
  const problem = await drawer.findByRole("alert");
  expect(problem.dataset["error"]).toBe("add_s3_invalid");
  expect(problem.textContent).not.toContain(credentials.access_key_id);
  expect(problem.textContent).not.toContain(credentials.secret_access_key);
  expect(drawer.getByLabelText("Bucket")).toHaveProperty("value", "workshop-files");
  expect(drawer.getByLabelText("Access key ID")).toHaveProperty("value", credentials.access_key_id);
  expect(drawer.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  expect(calls[0]).toMatchObject({ endpoint: "https://s3.example.invalid", region: "eu-west-1" });
  drawer.getByRole("button", { name: "S3-compatible" }).click();
  expect(drawer.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  drawer.getByRole("button", { name: "Filesystem" }).click();
  await drawer.findByRole("combobox", { name: "Server folder" });
  expect(drawer.queryByRole("alert")).toBeNull();
  expect(drawer.getByLabelText("Name")).toHaveProperty("value", "Cloud");
  drawer.getByRole("button", { name: "S3-compatible" }).click();
  expect(await drawer.findByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(drawer.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("a conflict requires a successful explicit reload before discarding the draft", async () => {
  const initial = { ...settings, roots: [] };
  let read = () => Response.json(initial);
  mountStorage(
    () => read(),
    () => new Response(null, { status: 409 }),
  );
  const storage = await storageRegion();
  const drawer = await add(storage);
  expect(drawer.queryByLabelText("Server folder")).toBeNull();
  fill(drawer, "Name", "Cloud");
  fill(drawer, "Bucket", "workshop-files");
  enterCredentials(drawer);
  await submit(drawer);
  expect((await drawer.findByRole("alert")).dataset["error"]).toBe("conflict");
  expect(drawer.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  read = () => new Response(null, { status: 500 });
  drawer.getByRole("button", { name: "Reload storage settings" }).click();
  await waitFor(() => expect(drawer.getByRole("alert").dataset["error"]).toBe("reload_failed"));
  expect(drawer.getByLabelText("Access key ID")).toHaveProperty("value", credentials.access_key_id);
  expect(drawer.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  // Identical data must still count as a completed reload.
  read = () => Response.json(initial);
  drawer.getByRole("button", { name: "Reload storage settings" }).click();
  const reopened = await add(storage);
  expect(reopened.getByLabelText("Name")).toHaveProperty("value", "");
  expect(reopened.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("reloading a conflict after encryption is withdrawn removes the Add action and drops the draft", async () => {
  let current = { ...settings, roots: [] };
  mountStorage(
    () => Response.json(current),
    () => new Response(null, { status: 409 }),
  );
  const storage = await storageRegion();
  const drawer = await add(storage);
  fill(drawer, "Name", "Cloud");
  fill(drawer, "Bucket", "workshop-files");
  enterCredentials(drawer);
  await submit(drawer);
  expect((await drawer.findByRole("alert")).dataset["error"]).toBe("conflict");

  current = { ...current, revision: "restricted", can_add_s3: false, locations: [bundled, folder] };
  drawer.getByRole("button", { name: "Reload storage settings" }).click();
  await storage.findByRole("group", { name: folder.name });
  await waitFor(() => expect(Boolean(storage.queryByRole("dialog"))).toBe(false));
  expect(Boolean(storage.queryByRole("button", { name: "Add location" }))).toBe(false);
  expect(Boolean(storage.queryByLabelText("Secret access key"))).toBe(false);
});

test.each(["bundled", "managed"] as const)("%s locations allow a rename without moving storage", async (kind) => {
  const protectedLocation = { ...bundled, kind, is_default: false, in_use: false };
  const current = { ...settings, locations: [protectedLocation, { ...folder, is_default: true }] };
  const { calls } = mountStorage(
    () => Response.json(current),
    () => Response.json({ ...current, locations: [{ ...protectedLocation, name: "Studio" }, current.locations[1]] }),
  );
  const storage = await storageRegion();
  const drawer = await manage(storage, bundled.name);
  expect(drawer.queryByRole("button", { name: "Remove location" })).toBeNull();
  expect(drawer.queryByRole("button", { name: "Test and save" })).toBeNull();
  expect(drawer.queryByLabelText("Access key ID")).toBeNull();
  expect(drawer.getByRole("button", { name: "Rename" })).toHaveProperty("disabled", true);
  fill(drawer, "Name", " Studio ");
  await submit(drawer, "Rename");
  expect((await storage.findByRole("group", { name: "Studio" })).getAttribute("aria-label")).toBe("Studio");
  expect(calls).toEqual([{ action: "rename", id: "local", name: "Studio", revision: "initial" }]);
});

test("rotation on an unavailable, in-use bucket requires both keys and leaves the destination fixed", async () => {
  const current = { ...settings, locations: [bundled, external] };
  const { calls } = mountStorage(
    () => Response.json(current),
    () => Response.json({ ...current, locations: [bundled, { ...external, available: true }] }),
  );
  const storage = await storageRegion();
  const drawer = await manage(storage, external.name, "Test connection");
  expect(drawer.getByLabelText("Endpoint (optional)")).toHaveProperty("readOnly", true);
  expect(drawer.getByLabelText("Bucket")).toHaveProperty("readOnly", true);
  expect(drawer.getByLabelText("Bucket")).toHaveProperty("value", "workshop-files");
  expect(drawer.getByLabelText("Region")).toHaveProperty("readOnly", true);
  expect(drawer.queryByRole("button", { name: "Remove location" })).toBeNull();
  fill(drawer, "Access key ID", credentials.access_key_id);
  expect(drawer.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  fill(drawer, "Secret access key", credentials.secret_access_key);
  await submit(drawer);
  const row = within(storage.getByRole("group", { name: external.name }));
  await row.findByRole("button", { name: "Make default" });
  expect(calls).toEqual([{ action: "rotate", id: "cloud", revision: "initial", ...credentials }]);
  const reopened = await manage(storage, external.name);
  expect(reopened.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(reopened.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("an unavailable non-default bucket cannot be retested without encryption", async () => {
  mountStorage(() => Response.json({ ...settings, can_add_s3: false, locations: [bundled, external] }));
  const storage = await storageRegion();
  const bucket = within(await storage.findByRole("group", { name: external.name }));
  expect(bucket.queryByRole("button", { name: "Test connection" })).toBeNull();
  expect(bucket.getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false);
});

test.each([
  { ...external, is_default: true, in_use: false },
  { ...folder, is_default: true, in_use: true },
] as const)(
  "the default $kind location cannot be removed and missing encryption prevents rotation",
  async (location) => {
    mountStorage(() => Response.json({ ...settings, roots: [], can_add_s3: false, locations: [location] }));
    const storage = await storageRegion();
    expect(storage.queryByRole("button", { name: "Test connection" })).toBeNull();
    const drawer = await manage(storage, location.name);
    expect(drawer.queryByLabelText("Access key ID")).toBeNull();
    expect(drawer.queryByRole("button", { name: "Remove location" })).toBeNull();
  },
);

test.each([folder, { ...external, in_use: false }])(
  "removing unused $kind storage requires confirmation",
  async (target) => {
    const { calls, tag } = mountStorage(
      () => Response.json({ ...settings, locations: [bundled, target] }),
      () => Response.json(settings),
    );
    const storage = await storageRegion();
    const drawer = await manage(storage, target.name);
    expect(document.activeElement).toBe(drawer.getByRole("heading", { name: `Manage ${target.name}` }));
    drawer.getByRole("button", { name: "Remove location" }).click();
    const heading = await drawer.findByRole("heading", { name: `Remove ${target.name}` });
    expect(document.activeElement).toBe(heading);
    drawer.getByRole("button", { name: "Cancel" }).click();
    await tag.updateComplete;
    expect(storage.queryByRole("dialog")).toBeNull();
    const row = within(storage.getByRole("group", { name: target.name }));
    expect(document.activeElement).toBe(row.getByRole("button", { name: "Manage" }));
    const reopened = await manage(storage, target.name);
    expect(calls).toEqual([]);
    reopened.getByRole("button", { name: "Remove location" }).click();
    (await reopened.findByRole("button", { name: "Remove" })).click();
    await waitFor(() => {
      expect(Boolean(storage.queryByRole("dialog"))).toBe(false);
      expect(Boolean(storage.queryByRole("group", { name: target.name }))).toBe(false);
    });
    expect(document.activeElement).toBe(storage.getByRole("heading", { name: "Storage locations" }));
    expect(calls).toEqual([{ action: "remove", revision: "initial", id: target.id }]);
  },
);

test("a location that became busy cannot be removed after reloading the conflict", async () => {
  let current = { ...settings, locations: [bundled, folder] };
  mountStorage(
    () => Response.json(current),
    () => new Response(null, { status: 409 }),
  );
  const storage = await storageRegion();
  const drawer = await manage(storage, folder.name);
  drawer.getByRole("button", { name: "Remove location" }).click();
  (await drawer.findByRole("button", { name: "Remove" })).click();
  expect((await drawer.findByRole("alert")).dataset["error"]).toBe("conflict");
  current = { ...current, revision: "after-transfer", locations: [bundled, { ...folder, in_use: true }] };
  drawer.getByRole("button", { name: "Reload storage settings" }).click();
  const reopened = await manage(storage, folder.name);
  expect(reopened.queryByRole("button", { name: "Remove location" })).toBeNull();
});
