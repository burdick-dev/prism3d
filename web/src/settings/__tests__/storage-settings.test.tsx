import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { settings as discover, settingsPath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";

const path = "/api/projects/storage/settings";
const bundled = {
  mode: "bundled",
  can_configure: true,
  destination_locked: false,
  revision: "initial",
  external: null,
  has_credentials: false,
};
const destination = { endpoint: null, bucket: "workshop-files", region: "us-east-1" };
const external = {
  ...bundled,
  mode: "external",
  revision: "connected",
  external: destination,
  has_credentials: true,
};
const credentials = { access_key_id: "example-id", secret_access_key: "example-secret" };

async function openSettings() {
  window.history.replaceState(null, "", "/settings");
  const user = userEvent.setup();
  render(<Settings />);
  const projects = within(await screen.findByRole("region", { name: "Projects" }));
  const storage = within(await projects.findByRole("region", { name: "Storage" }));
  return { user, projects, storage };
}

async function enterCredentials({ user, storage }: Awaited<ReturnType<typeof openSettings>>) {
  await user.type(storage.getByLabelText("Access key ID"), credentials.access_key_id);
  await user.type(storage.getByLabelText("Secret access key"), credentials.secret_access_key);
}

test("connects one workshop bucket through the backend and clears both credentials without leaving Settings", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: bundled },
    [`PUT ${path}`]: { body: external },
  });
  const page = await openSettings();
  const { user, projects, storage } = page;
  expect(await storage.findByText(/current storage: bundled/i)).toBeTruthy();
  expect(storage.getByText(/before the first import/i).textContent).toMatch(/no file migration/i);
  expect(storage.getByRole("radio", { name: "Use bundled storage" })).toHaveProperty("checked", true);
  await user.click(storage.getByRole("radio", { name: "Connect an existing bucket" }));
  expect(storage.getByLabelText(/endpoint/i)).toHaveProperty("value", "");
  expect(storage.getByLabelText("Region")).toHaveProperty("value", "us-east-1");
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", "");
  await user.type(storage.getByLabelText("Bucket"), "workshop-files");
  await enterCredentials(page);
  await user.click(storage.getByRole("button", { name: "Test and save" }));
  expect(await storage.findByText("Storage settings saved.")).toBeTruthy();
  expect(storage.getByText(/current storage: external/i)).toBeTruthy();
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", "");
  expect(api.sent("PUT", path)[0].body).toEqual({
    revision: "initial",
    mode: "external",
    ...destination,
    ...credentials,
  });
  expect(api.sent("PUT", settingsPath)).toEqual([]);
  expect(projects.getByRole("combobox", { name: "Provider" })).toHaveProperty("value", discover.provider);
  expect(window.location.pathname).toBe("/settings");
  expect(api.navigations()).toEqual([]);
  expect(localStorage.length).toBe(0);
  expect(sessionStorage.length).toBe(0);
});

test("switching to bundled storage submits only the mode and the current revision", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: external },
    [`PUT ${path}`]: { body: { ...bundled, revision: "switched" } },
  });
  const { user, storage } = await openSettings();
  await user.click(await storage.findByRole("radio", { name: "Use bundled storage" }));
  await user.click(storage.getByRole("button", { name: "Save storage" }));
  expect(await storage.findByText(/current storage: bundled/i)).toBeTruthy();
  expect(api.sent("PUT", path)[0].body).toEqual({ revision: "connected", mode: "bundled" });
  expect(storage.queryByLabelText("Access key ID")).toBeNull();
});

test("a rejected bucket access test preserves the draft without echoing an API error containing the keys", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: bundled },
    [`PUT ${path}`]: { status: 422, body: { error: "Refused example-id / example-secret" } },
  });
  const page = await openSettings();
  const { user, storage } = page;
  await user.click(await storage.findByRole("radio", { name: "Connect an existing bucket" }));
  await user.type(storage.getByLabelText(/endpoint/i), "https://s3.example.invalid");
  await user.type(storage.getByLabelText("Bucket"), "workshop-files");
  await user.clear(storage.getByLabelText("Region"));
  await user.type(storage.getByLabelText("Region"), "eu-west-1");
  await enterCredentials(page);
  await user.click(storage.getByRole("button", { name: "Test and save" }));
  const message = (await storage.findByRole("alert")).textContent;
  expect(message).toMatch(/could not test and save/i);
  expect(message).not.toMatch(/example-id|example-secret/);
  expect(storage.getByText(/current storage: bundled/i)).toBeTruthy();
  expect(storage.getByLabelText(/endpoint/i)).toHaveProperty("value", "https://s3.example.invalid");
  expect(storage.getByLabelText("Bucket")).toHaveProperty("value", "workshop-files");
  expect(storage.getByLabelText("Region")).toHaveProperty("value", "eu-west-1");
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", credentials.access_key_id);
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  expect(api.sent("PUT", path)[0].body).toMatchObject({ endpoint: "https://s3.example.invalid", region: "eu-west-1" });
  expect(api.navigations()).toEqual([]);
});

test("a conflict keeps credentials until the operator reloads and sees the newly locked destination", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: external },
    [`PUT ${path}`]: { status: 409, body: { error: "Project storage destination is locked" } },
  });
  const page = await openSettings();
  const { user, storage } = page;
  await storage.findByLabelText("Access key ID");
  await enterCredentials(page);
  await user.click(storage.getByRole("button", { name: "Test and save" }));
  expect((await storage.findByRole("alert")).textContent).toMatch(/changed or the destination is locked/i);
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", credentials.access_key_id);
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);
  expect(storage.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);

  api.route(`GET ${path}`, { status: 500 });
  await user.click(storage.getByRole("button", { name: "Reload storage settings" }));
  expect((await storage.findByRole("alert")).textContent).toMatch(/could not reload/i);
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", credentials.access_key_id);
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", credentials.secret_access_key);

  api.route(`GET ${path}`, { body: { ...bundled, revision: "locked", destination_locked: true } });
  await user.click(storage.getByRole("button", { name: "Reload storage settings" }));
  expect(await storage.findByText(/current storage: bundled/i)).toBeTruthy();
  expect(storage.getByText(/locked after the first import/i)).toBeTruthy();
  expect(storage.queryByRole("radio", { name: "Connect an existing bucket" })).toBeNull();
  expect(storage.queryByRole("button", { name: "Test and save" })).toBeNull();
});

test("locked external storage accepts new credentials for the saved endpoint, bucket and region only", async () => {
  const savedDestination = { endpoint: "https://s3.example.invalid", bucket: "private-bucket", region: "eu-west-1" };
  const locked = { ...external, external: savedDestination, destination_locked: true };
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: locked },
    [`PUT ${path}`]: { body: { ...locked, revision: "rotated" } },
  });
  const page = await openSettings();
  const { user, storage } = page;
  expect((await storage.findByText(/locked after the first import/i)).textContent).toMatch(/same destination/i);
  expect(storage.queryByRole("radio", { name: "Use bundled storage" })).toBeNull();
  expect(storage.getByLabelText(/endpoint/i)).toHaveProperty("readOnly", true);
  expect(storage.getByLabelText("Bucket")).toHaveProperty("readOnly", true);
  expect(storage.getByLabelText("Region")).toHaveProperty("readOnly", true);
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", "");
  await enterCredentials(page);
  await user.click(storage.getByRole("button", { name: "Test and save" }));
  expect(await storage.findByText("Storage settings saved.")).toBeTruthy();
  expect(api.sent("PUT", path)[0].body).toEqual({
    revision: "connected",
    mode: "external",
    ...savedDestination,
    ...credentials,
  });
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", "");
});

test("an existing external bucket without usable credentials explains how to restore access", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: { ...external, destination_locked: true, has_credentials: false } },
  });
  const { user, storage } = await openSettings();
  expect(await storage.findByText(/re-enter both keys for the same destination/i)).toBeTruthy();
  expect(storage.getByLabelText("Bucket")).toHaveProperty("value", "workshop-files");
  expect(storage.getByLabelText("Bucket")).toHaveProperty("readOnly", true);
  expect(storage.getByLabelText("Access key ID")).toHaveProperty("value", "");
  expect(storage.getByLabelText("Secret access key")).toHaveProperty("value", "");
  await user.type(storage.getByLabelText("Access key ID"), "example-id");
  expect(storage.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  await user.type(storage.getByLabelText("Secret access key"), "example-secret");
  expect(storage.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", false);
});

test("an incomplete PUT response does not count as a successful bundled save", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: external },
    [`PUT ${path}`]: { body: { mode: "bundled" } },
  });
  const { user, storage } = await openSettings();
  const choice = await storage.findByRole("radio", { name: "Use bundled storage" });
  await user.click(choice);
  await user.click(storage.getByRole("button", { name: "Save storage" }));
  expect((await storage.findByRole("alert")).textContent).toMatch(/could not save bundled storage/i);
  expect(storage.getByText(/current storage: external/i)).toBeTruthy();
  expect(choice).toHaveProperty("checked", true);
});

test("an external storage reply missing the endpoint cannot enable the editor", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: discover },
    [`GET ${path}`]: { body: { ...external, external: { ...destination, endpoint: undefined } } },
  });
  const { user, storage } = await openSettings();
  expect(await storage.findByText("Could not load storage settings.")).toBeTruthy();
  expect(storage.queryByRole("button", { name: "Test and save" })).toBeNull();
  api.route(`GET ${path}`, { body: external });
  await user.click(storage.getByRole("button", { name: "Retry storage settings" }));
  expect(await storage.findByLabelText("Bucket")).toHaveProperty("value", destination.bucket);
});

test.each([
  ["managed", "Managed", /managed by your deployment/i],
  ["unavailable", "Unavailable", /no project storage is configured/i],
  ["external", "External bucket", /storage settings are disabled/i],
] as const)("read-only %s mode shows status without exposing configuration", async (mode, label, status) => {
  fakeApi({
    [`GET ${settingsPath}`]: { status: 403 },
    [`GET ${path}`]: { body: { ...external, mode, can_configure: false } },
  });
  const { storage } = await openSettings();
  expect(await storage.findByText(status)).toBeTruthy();
  expect(storage.getByText(`Current storage: ${label}`)).toBeTruthy();
  expect(storage.queryByRole("radio")).toBeNull();
  expect(storage.queryByLabelText("Bucket")).toBeNull();
  expect(storage.queryByLabelText("Access key ID")).toBeNull();
  expect(storage.queryByLabelText("Secret access key")).toBeNull();
});

test("failure to load storage is retryable without hiding a working Discover configuration", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { body: discover }, [`GET ${path}`]: { status: 500 } });
  const { user, projects, storage } = await openSettings();
  expect(await storage.findByText("Could not load storage settings.")).toBeTruthy();
  expect(projects.getByRole("combobox", { name: "Provider" })).toHaveProperty("value", discover.provider);
  api.route(`GET ${path}`, { body: bundled });
  await user.click(storage.getByRole("button", { name: "Retry storage settings" }));
  expect(await storage.findByText(/current storage: bundled/i)).toBeTruthy();
});
