import { afterEach, expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/dom";
import { storageSettings } from "../../../settings/storage/data";
import {
  add,
  bundled,
  cleanup,
  credentials,
  enterCredentials,
  fill,
  folder,
  mountStorage,
  settings,
  storageRegion,
  submit,
} from "./storage-fixture";

afterEach(cleanup);

test("closing a resumed storage dialog returns to its trigger even if focus moved before it opened", async () => {
  const { tag } = mountStorage(() => Response.json(settings));
  const context = tag.settings;
  if (!context) throw new Error("Missing Settings context");
  const storage = await storageRegion();
  const manage = within(await storage.findByRole("group", { name: bundled.name })).getByRole("button", {
    name: "Manage",
  });
  const heading = storage.getByRole("heading", { name: "Storage locations" });
  manage.click();
  heading.focus();
  const dialog = await storage.findByRole("dialog", { name: `Manage ${bundled.name}` });

  tag.settings = { ...context, visible: false };
  await tag.updateComplete;
  expect(dialog).toHaveProperty("open", false);
  tag.settings = { ...context, visible: true };
  await tag.updateComplete;
  expect(dialog).toHaveProperty("open", true);
  dialog.dispatchEvent(new Event("cancel", { cancelable: true }));
  await tag.updateComplete;
  expect(document.activeElement === manage).toBe(true);
});

test.each([401, 403])("a storage write denied with %s clears the draft until access is verified", async (status) => {
  const roots = { ...settings, roots: [] };
  let read = () => Response.json(roots);
  mountStorage(
    () => read(),
    () => new Response(null, { status }),
  );
  const storage = await storageRegion();
  const dialog = await add(storage);
  fill(dialog, "Name", "Remote library");
  fill(dialog, "Bucket", "test-bucket");
  enterCredentials(dialog);
  await submit(dialog);
  expect((await storage.findByRole("alert")).dataset["error"]).toBe("storage_access_denied");
  expect(storage.queryByRole("dialog")).toBeNull();
  expect(storage.queryByRole("group", { name: bundled.name })).toBeNull();
  expect(screen.queryByLabelText("Secret access key")).toBeNull();

  // A network failure is not proof that the operator regained access.
  const attempted = Promise.withResolvers<void>();
  read = () => {
    attempted.resolve();
    return new Response(null, { status: 503 });
  };
  await submit(storage, "Retry storage settings");
  await attempted.promise;
  await waitFor(() =>
    expect(storage.getByRole("button", { name: "Retry storage settings" })).toHaveProperty("disabled", false),
  );
  expect(storage.queryByRole("group", { name: bundled.name })).toBeNull();

  read = () => Response.json({ ...roots, revision: "restored", locations: [folder] });
  await submit(storage, "Retry storage settings");
  await storage.findByRole("group", { name: folder.name });
  expect(storage.queryByRole("alert")).toBeNull();
  const recovered = await add(storage);
  expect(recovered.getByLabelText("Name")).toHaveProperty("value", "");
  expect(recovered.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("a failed background refresh keeps the last known locations until retry succeeds", async () => {
  let read = () => Response.json(settings);
  const { runtime } = mountStorage(() => read());
  const storage = await storageRegion();
  await storage.findByRole("group", { name: bundled.name });
  // Another consumer of the same published resource refreshes the shared cache.
  const consumer = runtime.watch(storageSettings, () => {});
  try {
    read = () => new Response(null, { status: 503 });
    consumer.retry();
    expect((await storage.findByRole("alert")).dataset["error"]).toBe("storage_load_failed");
    expect(storage.getByRole("group", { name: bundled.name }).getAttribute("aria-label")).toBe(bundled.name);
    read = () => Response.json({ ...settings, locations: [folder] });
    await submit(storage, "Retry storage settings");
    await storage.findByRole("group", { name: folder.name });
    expect(storage.queryByRole("alert")).toBeNull();
    expect(storage.queryByRole("group", { name: bundled.name })).toBeNull();
  } finally {
    consumer.unsubscribe();
  }
});

test("a background read denied by the server withdraws cached locations and clears the open draft", async () => {
  let read = () => Response.json(settings);
  const { runtime } = mountStorage(() => read());
  const storage = await storageRegion();
  const dialog = await add(storage);
  fill(dialog, "Name", "Server archive");
  const consumer = runtime.watch(storageSettings, () => {});
  try {
    read = () => new Response(null, { status: 403 });
    consumer.retry();
    expect((await storage.findByRole("alert")).dataset["error"]).toBe("storage_load_failed");
    expect(storage.queryByRole("group", { name: bundled.name })).toBeNull();
    expect(storage.queryByRole("dialog")).toBeNull();
    read = () => Response.json(settings);
    await submit(storage, "Retry storage settings");
    const reopened = await add(storage);
    expect(reopened.getByLabelText("Name")).toHaveProperty("value", "");
  } finally {
    consumer.unsubscribe();
  }
});

test("returning to Storage keeps the draft and the revision it was opened against", async () => {
  const initial = { ...settings, roots: [] };
  let read = () => Response.json(initial);
  const { tag, runtime, calls } = mountStorage(
    () => read(),
    () => new Response(null, { status: 409 }),
  );
  const context = tag.settings;
  if (!context) throw new Error("Missing Settings context");
  const dialog = await add(await storageRegion());
  fill(dialog, "Name", "Remote library");
  fill(dialog, "Bucket", "test-bucket");
  enterCredentials(dialog);
  tag.settings = { ...context, visible: false };
  await tag.updateComplete;
  expect(screen.queryByRole("dialog")).toBeNull();

  const updated = { ...initial, revision: "newer", locations: [bundled, folder] };
  read = () => Response.json(updated);
  const refreshed = Promise.withResolvers<void>();
  const consumer = runtime.watch(storageSettings, (value) => {
    if (value.status === "ready" && value.data.revision === "newer") refreshed.resolve();
  });
  try {
    consumer.retry();
    await refreshed.promise;
  } finally {
    consumer.unsubscribe();
  }

  tag.settings = { ...context, visible: true };
  const storage = await storageRegion();
  await storage.findByRole("group", { name: folder.name });
  const reopened = await storage.findByRole("dialog", { name: "Connect a storage location" });
  expect(reopened).toHaveProperty("open", true);
  expect(dialog.getByLabelText("Name")).toHaveProperty("value", "Remote library");
  expect(dialog.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  await submit(dialog);
  expect((await dialog.findByRole("alert")).dataset["error"]).toBe("conflict");
  expect(calls).toEqual([
    {
      action: "add_s3",
      revision: "initial",
      name: "Remote library",
      bucket: "test-bucket",
      endpoint: null,
      region: "us-east-1",
      ...credentials,
    },
  ]);
});
