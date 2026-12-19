import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { buffer } from "node:stream/consumers";
import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

test("a local STEP project opens without a listing and retains its original in Library", async ({ page }) => {
  await signIn(page);
  const library = "/api/projects/library";
  const listing = await page.request.get(library);
  const scope = listing.headers()["x-prism3d-import-scope"];
  expect(scope).toBeTruthy();
  const settings = await page.request.get("/api/projects/storage/settings");
  const { locations } = await settings.json();
  const destination = locations.find((entry: { is_default: boolean }) => entry.is_default);
  const original = Buffer.from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n");
  const id = randomUUID();
  // Exercise the authenticated API without pretending the proposed chooser has shipped.
  const upload = await page.request.post(`${library}/local`, {
    headers: { "X-Prism3D-Upload": "1", "X-Prism3D-Import-Scope": scope },
    multipart: {
      import_id: id,
      location_id: destination.id,
      storage_basis: "own_design",
      file: { name: "Local hinge.step", mimeType: "application/octet-stream", buffer: original },
    },
  });
  expect(upload.status()).toBe(201);
  const receipt = await page.request.get(`${library}/receipts/${id}`);
  expect(await receipt.json()).toEqual(await upload.json());
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/projects/library");
  await page.getByRole("searchbox", { name: "Search projects" }).fill("Local hinge");
  await page.getByRole("link", { name: "Local hinge", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Local hinge", exact: true })).toBeVisible();
  const revision = page.getByRole("group", { name: "Local hinge.step, revision 1", exact: true });
  await expect(revision).toBeVisible();
  await expect(page.getByRole("link", { name: /View on|Download 3MF/ })).toHaveCount(0);
  await expect(page.getByText(/Rebuilt from saved parts/)).toHaveCount(0);
  const pending = page.waitForEvent("download");
  await revision.getByRole("link", { name: "Download original" }).click();
  const download = await pending;
  expect(download.suggestedFilename()).toBe("Local hinge.step");
  expect(await buffer(await download.createReadStream())).toEqual(original);
});

test("a reviewed Inbox-only plan saves the listed original without a file part", async ({ page }) => {
  await signIn(page);
  const library = "/api/projects/library";
  const scope = (await page.request.get(library)).headers()["x-prism3d-import-scope"];
  const { locations } = await (await page.request.get("/api/projects/storage/settings")).json();
  const destination = locations.find((entry: { is_default: boolean }) => entry.is_default);
  const { files } = await (await page.request.get("/api/projects/inbox?name=Downloads")).json();
  const file = files.find((item: { name: string }) => item.name === "hook.3mf");
  const id = randomUUID();
  const plan = {
    import_id: randomUUID(),
    location_id: destination.id,
    storage_basis: "reviewed",
    destination: { type: "new", initial_entry_id: id, title: "Reviewed Inbox hook" },
    entries: [
      {
        id,
        target: { type: "initial_model" },
        inbox: { name: "Downloads", file_name: file.name, version: file.version },
        permission: {
          basis: "permission",
          evidence: { granted_by: "Designer", reference: "Test letter" },
          uses: { managed_storage: "allowed", editable_copy: "allowed" },
        },
      },
    ],
  };
  const headers = { "X-Prism3D-Import-Scope": scope };
  const upload = await page.request.post(`${library}/grouped`, {
    headers: { ...headers, "X-Prism3D-Upload": "1" },
    multipart: { plan: JSON.stringify(plan) },
  });
  expect(upload.status()).toBe(201);
  const receipt = await upload.json();
  expect(await (await page.request.get(`${library}/receipts/${plan.import_id}`, { headers })).json()).toEqual(receipt);
  expect(receipt.entries).toHaveLength(1);
  expect(receipt.entries[0].id).toBe(id);
  const original = await page.request.get(
    `${library}/${receipt.project_id}/revisions/${receipt.entries[0].revision_id}/original`,
  );
  expect(await original.body()).toEqual(await readFile(new URL("./fixtures/inbox/hook.3mf", import.meta.url)));
});

test("a phone shows revision credit and withholds a restricted snapshot ZIP", async ({ page }) => {
  await signIn(page);
  const library = "/api/projects/library";
  const scope = (await page.request.get(library)).headers()["x-prism3d-import-scope"];
  const { locations } = await (await page.request.get("/api/projects/storage/settings")).json();
  const destination = locations.find((entry: { is_default: boolean }) => entry.is_default);
  const id = randomUUID();
  const entry = {
    id,
    target: { type: "initial_model" },
    attribution: { creator: "Original artist", profile_author: "Profile editor", license: "Personal use" },
    permission: {
      basis: "permission",
      evidence: { granted_by: "Original artist", reference: "Private correspondence" },
      uses: { managed_storage: "allowed", editable_copy: "allowed", zip_export: "restricted" },
    },
  };
  const plan = {
    import_id: randomUUID(),
    location_id: destination.id,
    storage_basis: "reviewed",
    destination: { type: "new", initial_entry_id: id, title: "Reviewed hinge" },
    entries: [entry],
  };
  const reply = await page.request.post(`${library}/grouped`, {
    headers: { "X-Prism3D-Upload": "1", "X-Prism3D-Import-Scope": scope },
    multipart: {
      plan: JSON.stringify(plan),
      [id]: { name: "Reviewed.step", mimeType: "application/octet-stream", buffer: Buffer.from("STEP") },
    },
  });
  expect(reply.status()).toBe(201);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/projects/library");
  await page.getByRole("link", { name: "Reviewed hinge", exact: true }).click();
  const row = page.getByRole("group", { name: "Reviewed.step, revision 1", exact: true });
  await row.getByText("Attribution and permissions", { exact: true }).click();
  await expect(row.getByText("Profile editor")).toBeVisible();
  await expect(row.getByText("Personal use", { exact: true })).toBeVisible();
  await expect(page.getByText("Private correspondence")).toHaveCount(0);
  await page.getByRole("button", { name: "Snapshots", exact: true }).click();
  const panel = page.getByRole("region", { name: "Snapshots", exact: true });
  await panel.getByLabel("Snapshot name").fill("Review checkpoint");
  await panel.getByRole("button", { name: "Create snapshot" }).click();
  await expect(panel.getByText(/ZIP export unavailable: permission is restricted/)).toBeVisible();
  await expect(panel.getByRole("link", { name: "Download ZIP" })).toHaveCount(0);
  await expect(panel.getByRole("button", { name: "Restore as new project" })).toHaveCount(0);
});
