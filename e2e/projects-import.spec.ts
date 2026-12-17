import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import { strToU8, unzipSync, zipSync } from "fflate";
import { signIn } from "./sign-in";

const cover = Buffer.from(
  "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63d09d16ff1f0004380222fe06365c0000000049454e44ae426082",
  "hex",
);

const parts = {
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
  const listing = "https://models.example.test/listings/workshop-clip";
  await page.getByLabel("Original listing URL", { exact: true }).fill(listing);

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

  await expect(page.getByRole("heading", { name: "Workshop cable clip", exact: true })).toBeVisible();
  await expect(page.getByText(/Revision 1/)).toBeVisible();
  await expect(page.getByRole("link", { name: /View on models\.example\.test/i })).toHaveAttribute("href", listing);
  await expect(page.getByText("by Workshop Fixtures", { exact: true })).toBeVisible();
  await expect(page.getByText("CC BY 4.0", { exact: true })).toBeVisible();
  await expect(page.getByText("Use the wide opening for braided cables.")).toBeVisible();
  await expect(page.locator('img[src$="/cover"]')).toHaveJSProperty("naturalWidth", 1);
  const detail = page.url();

  await page.goto("/projects/library");
  await page.getByRole("searchbox", { name: "Search projects", exact: true }).fill("workshop cable");
  const saved = page.getByRole("link", { name: "Workshop cable clip" });
  await expect(saved).toHaveCount(1);
  await expect(page.locator('img[src$="/cover"]')).toHaveJSProperty("naturalWidth", 1);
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

test("importing from Discover saves the listing context when the 3MF has none", async ({ page }) => {
  await signIn(page);
  const listing = "https://www.printables.com/model/987-fixture-wall-hook";
  const preview = "https://imgs.search.brave.com/fixture-wall-hook";
  await page.route(preview, (route) => route.fulfill({ contentType: "image/png", body: cover }));
  await page.route("**/api/projects/discover/settings", (route) =>
    route.fulfill({
      json: {
        provider: "brave",
        providers: [{ id: "brave", name: "Brave Search" }],
        has_api_key: true,
        key_needs_replacement: false,
        credentials_available: true,
        communities: [{ domain: "printables.com", name: "Printables", custom: false }],
      },
    }),
  );
  await page.route("**/api/projects/discover/search", (route) =>
    route.fulfill({
      json: {
        results: [
          {
            title: "Fixture wall hook",
            url: listing,
            domain: "printables.com",
            snippet: "Fits a narrow wall rail.",
            thumbnail_url: preview,
          },
        ],
      },
    }),
  );
  await page.goto("/projects/");
  await page.getByRole("searchbox", { name: "Search model sites" }).fill("wall hook");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  await page.getByRole("link", { name: "Import this model" }).click();
  await expect(page.getByLabel("Original listing URL", { exact: true })).toHaveValue(listing);
  await page.getByLabel("3MF file", { exact: true }).setInputFiles({
    name: "untitled.3mf",
    mimeType: "model/3mf",
    buffer: Buffer.from(
      zipSync({
        "[Content_Types].xml": parts["[Content_Types].xml"],
        "_rels/.rels": parts["_rels/.rels"],
        "3D/3dmodel.model": strToU8('<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"/>'),
      }),
    ),
  });
  await page.getByRole("button", { name: "Save project", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Fixture wall hook" })).toBeVisible();
  await expect(page.getByText("Fits a narrow wall rail.")).toBeVisible();
  await expect(page.locator(`img[src="${preview}"]`)).toHaveJSProperty("naturalWidth", 1);
});
