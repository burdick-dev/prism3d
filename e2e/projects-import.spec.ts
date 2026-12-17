import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import { strToU8, unzipSync, zipSync } from "fflate";
import { signIn } from "./sign-in";

const parts = {
  "[Content_Types].xml": strToU8(`<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
<Default Extension="config" ContentType="application/json"/>
</Types>`),
  "_rels/.rels": strToU8(`<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/3dmodel.model"/>
</Relationships>`),
  "3D/3dmodel.model":
    strToU8(`<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" unit="millimeter">
<resources><object id="1" type="model"><mesh><vertices>
<vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="10" z="0"/><vertex x="0" y="0" z="10"/>
</vertices><triangles>
<triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>
<triangle v1="1" v2="2" v3="3"/><triangle v1="2" v2="0" v3="3"/>
</triangles></mesh></object></resources>
<build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 20 30 0"/></build>
</model>`),
  "Metadata/project_settings.config": strToU8('{"layer_height":"0.2"}'),
};

test("a 3MF import survives a lost response and downloads with its original parts", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Projects", exact: true }).click();
  await page.getByRole("link", { name: "Library", exact: true }).click();
  await page.getByRole("link", { name: "Import 3MF", exact: true }).click();

  await page.getByLabel("3MF file", { exact: true }).setInputFiles({
    name: "workshop-clip.3mf",
    mimeType: "model/3mf",
    buffer: Buffer.from(zipSync(parts)),
  });
  await page.getByLabel("Project name", { exact: true }).fill("Fixture cable clip");
  const listing = "https://models.example.test/listings/workshop-clip";
  await page.getByLabel("Original listing URL", { exact: true }).fill(listing);
  await page.getByLabel("Creator (optional)", { exact: true }).fill("Workshop Fixtures");
  await page.getByLabel("License (optional)", { exact: true }).fill("CC BY 4.0");

  // The server really saves the project. Only delivery of its first response fails.
  let firstSaveStatus: number | undefined;
  await page.route("**/api/projects/library", async (route) => {
    if (route.request().method() !== "POST" || firstSaveStatus !== undefined) return route.continue();
    firstSaveStatus = (await route.fetch()).status();
    await route.abort();
  });
  const save = page.getByRole("button", { name: "Save project", exact: true });
  await save.click();
  await expect(page.getByRole("alert")).toBeVisible();
  expect(firstSaveStatus).toBe(201);
  await expect(page.getByLabel("Original listing URL", { exact: true })).toHaveValue(listing);
  await save.click();

  await expect(page.getByRole("heading", { name: "Fixture cable clip", exact: true })).toBeVisible();
  await expect(page.getByText("Revision 1", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Original listing", exact: true })).toHaveAttribute("href", listing);
  await expect(page.getByText("Workshop Fixtures", { exact: true })).toBeVisible();
  await expect(page.getByText("CC BY 4.0", { exact: true })).toBeVisible();
  const detail = page.url();

  await page.goto("/projects/library");
  await page.getByRole("searchbox", { name: "Search projects", exact: true }).fill("fixture cable");
  const saved = page.getByRole("link", { name: "Fixture cable clip" });
  await expect(saved).toHaveCount(1);
  await saved.click();
  await expect(page).toHaveURL(detail);

  const downloaded = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download 3MF", exact: true }).click();
  const file = await downloaded;
  expect(file.suggestedFilename()).toBe("workshop-clip.3mf");
  expect(unzipSync(await readFile(await file.path()))).toEqual(parts);

  await page.goto("/settings");
  const storage = page.getByRole("region", { name: "Storage", exact: true });
  await expect(storage.getByText(/current storage: bundled storage/i)).toBeVisible();
  await expect(storage.getByText(/storage is locked after the first import/i)).toBeVisible();
  await expect(storage.getByRole("radio", { name: "Connect an existing bucket" })).toHaveCount(0);
});
