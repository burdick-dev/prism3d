import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { buffer } from "node:stream/consumers";
import { expect, type Page, test } from "@playwright/test";
import { required } from "./required";
import { signIn } from "./sign-in";

const library = "/api/projects/library";

async function importContext(page: Page) {
  await signIn(page);
  const listing = await page.request.get(library);
  const scope = required(listing.headers()["x-prism3d-import-scope"], "the import scope header");
  expect(scope).toBeTruthy();
  const settings = await page.request.get("/api/projects/storage/settings");
  const { locations } = await settings.json();
  const destination = locations.find((entry: { is_default: boolean }) => entry.is_default);
  return { headers: { "X-Prism3D-Upload": "1", "X-Prism3D-Import-Scope": scope }, location_id: destination.id };
}

test("a local STEP project opens without a listing and retains its original in Library", async ({ page }) => {
  const { headers, location_id } = await importContext(page);
  const original = Buffer.from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n");
  const id = randomUUID();
  // Exercise the authenticated API without pretending the proposed chooser has shipped.
  const upload = await page.request.post(`${library}/local`, {
    headers,
    multipart: {
      import_id: id,
      location_id,
      file: { name: "Local hinge.step", mimeType: "application/octet-stream", buffer: original },
    },
  });
  expect(upload.status()).toBe(201);
  const receipt = await page.request.get(`${library}/receipts/${id}`);
  const project = await upload.json();
  expect(await receipt.json()).toEqual(project);
  const history = await (await page.request.get(`${library}/${project.id}/files`)).json();
  const first = history.files[0].revisions[0];
  expect(first).toMatchObject({ id: project.revision_id, origin: "attributed_import" });
  expect(first).not.toHaveProperty("permissions");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/projects/library");
  await page.getByRole("searchbox", { name: "Search projects" }).fill("Local hinge");
  await page.getByRole("link", { name: "Local hinge", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Local hinge", exact: true })).toBeVisible();
  const revision = page.getByRole("group", { name: "Local hinge.step, revision 1", exact: true });
  await expect(revision).toBeVisible();
  await expect(revision.getByText(/own design|permission/i)).toHaveCount(0);
  await expect(page.getByRole("link", { name: /View on|Download 3MF/ })).toHaveCount(0);
  await expect(page.getByText(/Rebuilt from saved parts/)).toHaveCount(0);
  const pending = page.waitForEvent("download");
  await revision.getByRole("link", { name: "Download original" }).click();
  const download = await pending;
  expect(download.suggestedFilename()).toBe("Local hinge.step");
  expect(await buffer(await download.createReadStream())).toEqual(original);
});

test("an Inbox original can start a new history with its credit and no declaration", async ({ page }) => {
  const { headers, location_id } = await importContext(page);
  const { files } = await (await page.request.get("/api/projects/inbox?name=Downloads")).json();
  const file = files.find((item: { name: string }) => item.name === "hook.3mf");
  const id = randomUUID();
  const attribution = { creator: "Hook designer", license: "Personal use" };
  const plan = {
    import_id: randomUUID(),
    location_id,
    destination: { type: "new", initial_entry_id: id, title: "Reviewed Inbox hook" },
    entries: [
      {
        id,
        target: { type: "initial_model" },
        inbox: { name: "Downloads", file_name: file.name, version: file.version },
        attribution,
      },
    ],
  };
  const upload = await page.request.post(`${library}/grouped`, {
    headers,
    multipart: { plan: JSON.stringify(plan) },
  });
  expect(upload.status()).toBe(201);
  const receipt = await upload.json();
  expect(await (await page.request.get(`${library}/receipts/${plan.import_id}`, { headers })).json()).toEqual(receipt);
  expect(receipt.entries).toHaveLength(1);
  expect(receipt.entries[0].id).toBe(id);
  const project_id = receipt.project_id;
  const revision_id = receipt.entries[0].revision_id;
  const source = `${library}/${project_id}`;
  const original = await page.request.get(`${source}/revisions/${revision_id}/original`);
  const bytes = await readFile(new URL("./fixtures/inbox/hook.3mf", import.meta.url));
  expect(await original.body()).toEqual(bytes);
  const { location_revision } = await (await page.request.get(source)).json();
  const history = await (await page.request.get(`${source}/files`)).json();
  const first = history.files[0].revisions[0];
  expect(first).toMatchObject({ id: revision_id, origin: "attributed_import", attribution: { user: attribution } });
  expect(first).not.toHaveProperty("permissions");

  const data = {
    import_id: randomUUID(),
    location_id,
    source: { project_id, revision_id, generation: history.generation, location_revision },
    destination: { type: "new", title: "Hook variant" },
  };
  const copy = await page.request.post(`${library}/from-revision`, { headers, data });
  expect(copy.status()).toBe(201);
  const saved = await copy.json();
  expect(saved.project_id).not.toBe(project_id);
  expect(saved.entries[0].id).toBe(data.import_id);
  expect(await (await page.request.get(`${library}/receipts/${data.import_id}`, { headers })).json()).toEqual(saved);
  const target = `${library}/${saved.project_id}`;
  const copied = await (await page.request.get(`${target}/files`)).json();
  const revision = copied.files[0].revisions[0];
  expect(revision).toMatchObject({
    id: saved.entries[0].revision_id,
    origin: "revision",
    source_revision: { project_id, revision_id },
    attribution: { user: attribution },
  });
  expect(revision).not.toHaveProperty("permissions");
  expect(await (await page.request.get(`${target}/revisions/${revision.id}/original`)).body()).toEqual(bytes);
});

test("a phone shows optional credit and snapshot actions despite legacy restrictions, whose private evidence is absent from the history", async ({
  page,
}) => {
  const { headers, location_id } = await importContext(page);
  const id = randomUUID();
  const entry = {
    id,
    target: { type: "initial_model" },
    attribution: { creator: "Original artist", profile_author: "Profile editor", license: "Personal use" },
    permission: {
      basis: "permission",
      evidence: { granted_by: "Original artist", reference: "Private correspondence" },
      uses: {
        managed_storage: "restricted",
        editable_copy: "restricted",
        zip_export: "restricted",
        restore: "restricted",
      },
    },
  };
  const plan = {
    import_id: randomUUID(),
    location_id,
    storage_basis: "reviewed",
    destination: { type: "new", initial_entry_id: id, title: "Reviewed hinge" },
    entries: [entry],
  };
  const reply = await page.request.post(`${library}/grouped`, {
    headers,
    multipart: {
      plan: JSON.stringify(plan),
      [id]: { name: "Reviewed.step", mimeType: "application/octet-stream", buffer: Buffer.from("STEP") },
    },
  });
  expect(reply.status()).toBe(201);
  const { project_id } = await reply.json();
  const history = await (await page.request.get(`${library}/${project_id}/files`)).json();
  expect(history.files[0].revisions[0]).not.toHaveProperty("permissions");
  // The evidence a person gave in private must be nowhere in the answer, under any field.
  expect(JSON.stringify(history)).not.toContain("Private correspondence"); // allow-text-assert: private input is absent
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/projects/library");
  await page.getByRole("link", { name: "Reviewed hinge", exact: true }).click();
  const row = page.getByRole("group", { name: "Reviewed.step, revision 1", exact: true });
  await row.getByLabel("Attribution for Reviewed.step, revision 1", { exact: true }).click();
  await expect(row.getByText("Profile editor")).toBeVisible();
  await expect(row.getByText("Personal use", { exact: true })).toBeVisible();
  await expect(page.getByText(/private correspondence|permission|ZIP export:/i)).toHaveCount(0);
  await page.getByRole("button", { name: "Snapshots", exact: true }).click();
  const panel = page.getByRole("region", { name: "Snapshots", exact: true });
  await panel.getByLabel("Snapshot name").fill("Review checkpoint");
  const snapshots = `${library}/${project_id}/snapshots`;
  const created = page.waitForResponse(
    (reply) => reply.request().method() === "POST" && reply.url().endsWith(snapshots),
  );
  await panel.getByRole("button", { name: "Create snapshot" }).click();
  const checkpoint = await (await created).json();
  const snapshot = await (await page.request.get(`${snapshots}/${checkpoint.id}`)).json();
  expect(snapshot).not.toHaveProperty("zip_export");
  expect(snapshot).not.toHaveProperty("restore");
  expect(snapshot.files[0]).not.toHaveProperty("permissions");
  expect(snapshot.files[0].attribution.user).toMatchObject(entry.attribution);
  await expect(panel.getByRole("link", { name: "Download ZIP" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Restore as new project" })).toBeVisible();
});
