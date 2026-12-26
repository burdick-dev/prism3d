import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  add,
  bundled,
  cleanup,
  credentials,
  destination,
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

test("only available alternatives can become default and the save answer moves the default", async () => {
  const current = { ...settings, locations: [bundled, folder, external] };
  const saved = {
    ...current,
    locations: [{ ...bundled, is_default: false }, { ...folder, is_default: true }, external],
  };
  const { calls } = mountStorage(
    () => Response.json(current),
    () => Response.json(saved),
  );
  const storage = await storageRegion();
  expect(storage.getByRole("link", { name: "Manage quotas and storage policies" }).getAttribute("href")).toBe(
    "/workshop/settings?category=storage",
  );
  expect(
    within(await storage.findByRole("group", { name: bundled.name })).queryByRole("button", { name: "Make default" }),
  ).toBeNull();
  expect(
    within(storage.getByRole("group", { name: external.name })).queryByRole("button", { name: "Make default" }),
  ).toBeNull();
  within(storage.getByRole("group", { name: folder.name }))
    .getByRole("button", { name: "Make default" })
    .click();
  const original = within(storage.getByRole("group", { name: bundled.name }));
  await waitFor(() => expect(original.getByRole("button", { name: "Make default" })).toHaveProperty("disabled", false));
  expect(
    within(storage.getByRole("group", { name: folder.name })).queryByRole("button", { name: "Make default" }),
  ).toBeNull();
  expect(calls).toEqual([{ action: "make_default", id: "files", revision: "initial" }]);
});

test.each([
  ["server error", () => new Response(null, { status: 500 })],
  ["invalid root", () => Response.json({ ...settings, roots: [null] })],
  ["missing locations", () => Response.json({ ...settings, locations: null })],
  ["unknown kind", () => Response.json({ ...settings, locations: [{ ...folder, kind: "other" }] })],
  ["invalid folder", () => Response.json({ ...settings, locations: [{ ...folder, root: 42 }] })],
  [
    "missing endpoint",
    () =>
      Response.json({ ...settings, locations: [{ ...external, external: { ...destination, endpoint: undefined } }] }),
  ],
] as const)("storage reads can recover after a %s", async (_, unavailable) => {
  let read = unavailable;
  mountStorage(() => read());
  const storage = await storageRegion();
  expect((await storage.findByRole("alert")).dataset["error"]).toBe("storage_load_failed");
  expect(storage.queryByRole("button", { name: "Add location" })).toBeNull();
  await screen.findByRole("heading", { name: "Discover communities" });
  read = () => Response.json(settings);
  storage.getByRole("button", { name: "Retry storage settings" }).click();
  expect((await storage.findByRole("group", { name: bundled.name })).getAttribute("aria-label")).toBe(bundled.name);
  expect(storage.queryByRole("alert")).toBeNull();
});

test("an empty workshop with no eligible roots or encryption offers no Add action", async () => {
  const { tag } = mountStorage(() => Response.json({ ...settings, roots: [], can_add_s3: false, locations: [] }));
  const storage = await storageRegion();
  await waitFor(() => expect(Boolean(storage.queryByRole("status", { name: "Loading storage settings" }))).toBe(false));
  expect(storage.queryByRole("group")).toBeNull();
  expect(storage.queryByRole("button", { name: "Add location" })).toBeNull();
  expect(storage.queryByRole("alert")).toBeNull();
  let entry: unknown;
  tag.addEventListener("learn-more", (event) => {
    if (event instanceof CustomEvent) entry = event.detail;
  });
  storage.getByRole("button", { name: "Learn more" }).click();
  expect(entry).toBe("projects.storage-locations");
});

test("switching sessions aborts an old read and does not reveal its locations", async () => {
  const pending = Promise.withResolvers<Response>();
  const started = Promise.withResolvers<AbortSignal>();
  let read = (init: RequestInit) => {
    if (init.signal) started.resolve(init.signal);
    return pending.promise;
  };
  const { runtime } = mountStorage((init) => read(init));
  const storage = await storageRegion();
  await storage.findByRole("status", { name: "Loading storage settings" });
  const signal = await started.promise;
  read = async () => Response.json({ ...settings, locations: [folder] });
  runtime.setSession({ epoch: 2, access: { role: "admin", profile: "replacement", version: 1 } });
  await screen.findByRole("group", { name: folder.name });
  expect(signal.aborted).toBe(true);
  pending.resolve(Response.json(settings));
  await pending.promise;
  expect(screen.queryByRole("group", { name: bundled.name })).toBeNull();
});

test("invalid save results never change the default or show a server-supplied message", async () => {
  const current = { ...settings, locations: [bundled, folder] };
  let write = () => Response.json({ ...settings, locations: [{ ...folder, in_use: undefined }] });
  mountStorage(
    () => Response.json(current),
    () => write(),
  );
  const storage = await storageRegion();
  const change = await storage.findByRole("button", { name: "Make default" });
  change.click();
  expect((await storage.findByRole("alert")).dataset["error"]).toBe("save_failed");
  write = () => Response.json({ error: "private upstream location" }, { status: 422 });
  change.click();
  const problem = await waitFor(() => {
    const alert = storage.getByRole("alert");
    expect(alert.dataset["error"]).toBe("make_default_invalid");
    return alert;
  });
  expect(problem.textContent).not.toContain("private upstream location"); // allow-text-assert: upstream detail stays private
  expect(
    within(storage.getByRole("group", { name: bundled.name })).queryByRole("button", { name: "Make default" }),
  ).toBeNull();
});

test("a filesystem-only workshop sends the chosen named root and uses the returned revision", async () => {
  const current = { ...settings, can_add_s3: false };
  const added = { ...current, revision: "after-add", locations: [bundled, folder], roots: ["Server disk"] };
  const newDefault = {
    ...added,
    locations: [
      { ...bundled, is_default: false },
      { ...folder, is_default: true },
    ],
  };
  let write = () => Response.json(added);
  const { calls } = mountStorage(
    () => Response.json(current),
    () => write(),
  );
  const storage = await storageRegion();
  const dialog = await add(storage);
  expect(dialog.queryByRole("button", { name: "S3-compatible" })).toBeNull();
  expect(dialog.queryByLabelText("Access key ID")).toBeNull();
  const roots = dialog.getByRole("combobox", { name: "Server folder" });
  expect(within(roots).getByRole("option", { name: "Server disk", selected: true }).getAttribute("value")).toBe(
    "Server disk",
  );
  expect(within(roots).getByRole("option", { name: "NAS mount" }).getAttribute("value")).toBe("NAS mount");
  expect(dialog.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  fireEvent.change(roots, { target: { value: "NAS mount" } });
  fill(dialog, "Name", " Design Archive ");
  await submit(dialog);
  await storage.findByRole("group", { name: folder.name });
  expect(
    within(storage.getByRole("group", { name: bundled.name })).queryByRole("button", { name: "Make default" }),
  ).toBeNull();
  const reopened = await add(storage);
  expect(reopened.queryByRole("option", { name: "NAS mount" })).toBeNull();
  reopened.getByRole("button", { name: "Cancel" }).click();
  write = () => Response.json(newDefault);
  const oldDefault = within(storage.getByRole("group", { name: bundled.name }));
  (await storage.findByRole("button", { name: "Make default" })).click();
  await oldDefault.findByRole("button", { name: "Make default" });
  expect(calls).toEqual([
    { action: "add_filesystem", revision: "initial", name: "Design Archive", root: "NAS mount" },
    { action: "make_default", revision: "after-add", id: "files" },
  ]);
});

test("a refused filesystem probe keeps the name but never displays the private path", async () => {
  const reply = Promise.withResolvers<Response>();
  mountStorage(
    () => Response.json(settings),
    () => reply.promise,
  );
  const dialog = await add(await storageRegion());
  fill(dialog, "Name", "Archive");
  const action = dialog.getByRole("button", { name: "Test and save" });
  await submit(dialog);
  await dialog.findByRole("status");
  expect(action).toHaveProperty("disabled", true);
  expect(dialog.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true);
  reply.resolve(Response.json({ error: "No access to /private/archive" }, { status: 422 }));
  const problem = await dialog.findByRole("alert");
  expect(problem.dataset["error"]).toBe("add_filesystem_invalid");
  expect(problem.textContent).not.toContain("/private/archive"); // allow-text-assert: the private server path is absent
  expect(dialog.getByLabelText("Name")).toHaveProperty("value", "Archive");
  expect(action).toHaveProperty("disabled", false);
});

test("saving an S3 bucket sends credentials only in the write, then reopens with blank keys", async () => {
  const storageLengths = [localStorage.length, sessionStorage.length];
  const { calls } = mountStorage(
    () => Response.json(settings),
    () => Response.json({ ...settings, locations: [bundled, external] }),
  );
  const storage = await storageRegion();
  const dialog = await add(storage);
  expect(dialog.getByRole("button", { name: "Filesystem", pressed: true }).getAttribute("aria-pressed")).toBe("true");
  dialog.getByRole("button", { name: "S3-compatible" }).click();
  await dialog.findByLabelText("Access key ID");
  expect(dialog.queryByLabelText("Server folder")).toBeNull();
  expect(dialog.getByLabelText("Endpoint (optional)")).toHaveProperty("value", "");
  expect(dialog.getByLabelText("Region")).toHaveProperty("value", "us-east-1");
  expect(dialog.getByLabelText("Access key ID")).toHaveProperty("type", "password");
  expect(dialog.getByLabelText("Secret access key")).toHaveProperty("type", "password");
  fill(dialog, "Name", "Offsite Storage");
  fill(dialog, "Bucket", " workshop-files ");
  enterCredentials(dialog);
  await submit(dialog);
  await storage.findByRole("group", { name: external.name });
  await waitFor(() => expect(Boolean(storage.queryByRole("dialog"))).toBe(false));
  expect(calls).toEqual([
    { action: "add_s3", revision: "initial", name: "Offsite Storage", ...destination, ...credentials },
  ]);
  expect([localStorage.length, sessionStorage.length]).toEqual(storageLengths);
  const rotation = await manage(storage, external.name);
  expect(rotation.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(rotation.getByLabelText("Secret access key")).toHaveProperty("value", "");
});
