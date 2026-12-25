import { buffer } from "node:stream/consumers";
import { expect, type Page } from "@playwright/test";
import { strToU8, type Unzipped, unzipSync, zipSync } from "fflate";

export const cover = Buffer.from(
  "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63d09d16ff1f0004380222fe06365c0000000049454e44ae426082",
  "hex",
);

export const parts = {
  "[Content_Types].xml": strToU8(`<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
<Default Extension="config" ContentType="application/json"/>
<Default Extension="png" ContentType="image/png"/>
</Types>`),
  "_rels/.rels": strToU8(`<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/3dmodel.model"/>
</Relationships>`),
  "3D/3dmodel.model":
    strToU8(`<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" unit="millimeter">
<metadata name="Title">Workshop cable clip</metadata>
<metadata name="Designer">Workshop Fixtures</metadata>
<metadata name="License">CC BY 4.0</metadata>
<metadata name="ProfileAuthor">Workshop Profiles</metadata>
<metadata name="ProfileTitle">Two-material cable clip</metadata>
<metadata name="Description">&lt;p&gt;Use the wide opening for braided cables.&lt;/p&gt;</metadata>
<resources><object id="1" type="model"><mesh><vertices>
<vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="10" z="0"/><vertex x="0" y="0" z="10"/>
</vertices><triangles>
<triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>
<triangle v1="1" v2="2" v3="3"/><triangle v1="2" v2="0" v3="3"/>
</triangles></mesh></object></resources>
<build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 20 30 0"/></build>
</model>`),
  "Metadata/project_settings.config": strToU8('{"layer_height":"0.2"}'),
  "Auxiliaries/Model Pictures/cover.png": new Uint8Array(cover),
};

export function clipFile(name: string) {
  // Same parts, distinct ZIP metadata that a rebuild cannot recover.
  return { name, mimeType: "model/3mf", buffer: Buffer.from(zipSync(parts, { comment: name })) };
}

export const listing = "https://www.printables.com/model/987-fixture-wall-hook";

export async function importClip(page: Page, filename: string, title: string) {
  await page.goto("/projects/library/import?source=listing");
  const clip = clipFile(filename);
  await page.getByLabel("3MF file", { exact: true }).setInputFiles(clip);
  await page.getByLabel("Project name", { exact: true }).fill(title);
  await page.getByLabel("Original listing URL", { exact: true }).fill(listing);
  const [saved] = await Promise.all([
    page.waitForResponse(
      (response) =>
        response.request().method() === "POST" && new URL(response.url()).pathname === "/api/projects/library",
    ),
    page.getByRole("button", { name: "Save project", exact: true }).click(),
  ]);
  expect(saved.status()).toBe(201);
  await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
  return clip;
}

export async function download(page: Page, name: string) {
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("link", { name, exact: true }).click(),
  ]);
  return file;
}

export async function expectProjectDownloads(
  page: Page,
  source: { name: string; buffer: Buffer },
  expectedParts: Unzipped,
) {
  const rebuilt = await download(page, "Download 3MF");
  expect(new URL(rebuilt.url()).pathname.split("/").at(-1)).toBe("download");
  expect(rebuilt.suggestedFilename()).toBe(source.name);
  expect(unzipSync(await buffer(await rebuilt.createReadStream()))).toEqual(expectedParts);

  const original = await download(page, "Download original");
  expect(original.url()).toBe(rebuilt.url().replace(/\/download$/, "/original"));
  expect(original.suggestedFilename()).toBe(source.name);
  expect(await buffer(await original.createReadStream())).toEqual(source.buffer);
}

export function clipMesh(width: number) {
  return {
    name: "clip.obj",
    mimeType: "model/obj",
    buffer: Buffer.from(`v 0 0 0\r\nv ${width} 0 0\r\nv 0 8 0\r\nf 1 2 3\r\n`),
  };
}

interface MeshRevision {
  readonly number: number;
  readonly parent: number | null;
  readonly mesh: ReturnType<typeof clipMesh>;
}

export async function saveMesh(page: Page, { number, parent, mesh }: MeshRevision) {
  const files = page.getByRole("region", { name: "Files", exact: true });
  const action = parent === null ? "Add file" : "Save revision";
  const trigger = parent === null ? action : `Save revision from ${mesh.name}, revision ${parent}`;
  await files.getByRole("button", { name: trigger, exact: true }).click();
  const dialog = page.getByRole("dialog", { name: action, exact: true });
  await dialog.getByLabel("Project file", { exact: true }).setInputFiles(mesh);
  await dialog.getByRole("button", { name: action, exact: true }).click();
  const name = `Download ${mesh.name}, revision ${number}`;
  await expect(files.getByRole("link", { name, exact: true })).toBeVisible();
}

export async function importBranchedClip(page: Page) {
  await importClip(page, "branch-clip.3mf", "Clip with branches");
  const revisions = [
    { number: 1, parent: null, mesh: clipMesh(10) },
    { number: 2, parent: 1, mesh: clipMesh(12) },
    { number: 3, parent: 2, mesh: clipMesh(14) },
    { number: 4, parent: 2, mesh: clipMesh(16) },
  ];
  for (const revision of revisions) await saveMesh(page, revision);
  await page.reload();
  return revisions;
}

export async function openClipRevisionMap(page: Page) {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ colorScheme: "light" });
  const files = page.getByRole("region", { name: "Files", exact: true });
  const browser = files.getByRole("navigation", { name: "File browser" });
  await browser.getByRole("button", { name: "Branched", exact: true }).click();
  await browser.getByRole("button", { name: /clip\.obj/ }).click();
  const map = files.getByRole("navigation", { name: "Revision map for clip.obj" });
  for (const number of [3, 4]) {
    await expect(map.getByRole("link", { name: `Revision ${number}, from 2, tip`, exact: true })).toBeVisible();
  }
  return map;
}

export async function addRepresentation(page: Page, name: string, model: string, source?: string) {
  await page.getByRole("button", { name: "Add file", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Add file", exact: true });
  await dialog.getByLabel("Project file", { exact: true }).setInputFiles({
    name,
    mimeType: "application/octet-stream",
    buffer: Buffer.from(`Sample ${name}`),
  });
  await dialog.getByRole("combobox", { name: "Model", exact: true }).selectOption({ label: model });
  if (source) {
    await dialog.getByRole("checkbox", { name: `· ${source}, revision 1` }).check();
    await dialog.getByRole("textbox", { name: "Tool", exact: true }).fill("Workshop slicer 2.3");
    await dialog.getByRole("textbox", { name: "Settings", exact: true }).fill("PETG · 0.2 mm");
  }
  await dialog.getByRole("button", { name: "Add file", exact: true }).click();
  await expect(page.getByRole("link", { name: `Download ${name}, revision 1`, exact: true })).toBeVisible();
}
