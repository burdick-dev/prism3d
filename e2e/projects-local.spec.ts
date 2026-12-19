import { randomUUID } from "node:crypto";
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
  const revision = page.getByRole("group", { name: "Local hinge.step, revision 1" });
  await expect(revision).toBeVisible();
  await expect(page.getByRole("link", { name: /View on|Download 3MF/ })).toHaveCount(0);
  await expect(page.getByText(/Rebuilt from saved parts/)).toHaveCount(0);
  const pending = page.waitForEvent("download");
  await revision.getByRole("link", { name: "Download original" }).click();
  const download = await pending;
  expect(download.suggestedFilename()).toBe("Local hinge.step");
  expect(await buffer(await download.createReadStream())).toEqual(original);
});
