import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { buffer } from "node:stream/consumers";
import { expect, type Page, type Response, test } from "@playwright/test";
import { strToU8, type Unzipped, unzipSync, zipSync } from "fflate";
import { required } from "./required";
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

function clipFile(name: string) {
  // Same parts, distinct ZIP metadata that a rebuild cannot recover.
  return { name, mimeType: "model/3mf", buffer: Buffer.from(zipSync(parts, { comment: name })) };
}

async function download(page: Page, name: string) {
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("link", { name, exact: true }).click(),
  ]);
  return file;
}

async function expectProjectDownloads(page: Page, source: { name: string; buffer: Buffer }, expectedParts: Unzipped) {
  const rebuilt = await download(page, "Download 3MF");
  expect(new URL(rebuilt.url()).pathname.split("/").at(-1)).toBe("download");
  expect(rebuilt.suggestedFilename()).toBe(source.name);
  expect(unzipSync(await buffer(await rebuilt.createReadStream()))).toEqual(expectedParts);

  const original = await download(page, "Download original");
  expect(original.url()).toBe(rebuilt.url().replace(/\/download$/, "/original"));
  expect(original.suggestedFilename()).toBe(source.name);
  expect(await buffer(await original.createReadStream())).toEqual(source.buffer);
}

function isImportReceipt(response: Response) {
  return response.status() === 200 && new URL(response.url()).pathname.startsWith("/api/projects/library/receipts/");
}

// The server really saves the project. Only delivery of its first response fails.
async function loseFirstSaveResponse(
  page: Page,
  beforeAbort?: () => Promise<void>,
  endpoint = "**/api/projects/library",
) {
  let status: number | undefined;
  let uploads = 0;
  let receipts = 0;
  page.on("response", (response) => {
    if (isImportReceipt(response)) receipts++;
  });
  await page.route(endpoint, async (route) => {
    if (route.request().method() !== "POST") return route.continue();
    if (++uploads > 1) return route.continue();
    status = (await route.fetch()).status();
    await beforeAbort?.();
    await route.abort();
  });
  return () => ({ status, uploads, receipts });
}

test("a lost import response preserves both the rebuilt 3MF and the exact original", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Library", exact: true }).click();
  await page.getByRole("link", { name: "Discover", exact: true }).click();
  const legacy = page.getByRole("link", { name: "Import 3MF", exact: true });
  await expect(legacy).toHaveAttribute("href", "/library/import?source=listing");
  await legacy.click();
  await expect(page).toHaveURL("/library/import?source=listing");

  const clip = clipFile("workshop-clip.3mf");
  await page.getByLabel("3MF file", { exact: true }).setInputFiles(clip);
  const listing = "https://models.example.test/listings/workshop-clip";
  await page.getByLabel("Original listing URL", { exact: true }).fill(listing);

  const firstSaveStatus = await loseFirstSaveResponse(page);
  const save = page.getByRole("button", { name: "Save project", exact: true });
  await save.click();
  await expect(page.getByRole("alert")).toBeVisible();
  expect(firstSaveStatus().status).toBe(201);
  await expect(page.getByLabel("Original listing URL", { exact: true })).toHaveValue(listing);
  await page.getByRole("button", { name: "Retry import" }).click();

  await expect(page.getByRole("heading", { name: "Workshop cable clip", exact: true })).toBeVisible();
  expect(firstSaveStatus()).toEqual({ status: 201, uploads: 1, receipts: 1 });
  await expect(page.getByText(/Revision 1/)).toBeVisible();
  await expect(page.getByRole("link", { name: /View on models\.example\.test/i })).toHaveAttribute("href", listing);
  await expect(page.getByText("by Workshop Fixtures", { exact: true })).toBeVisible();
  await expect(page.getByRole("definition").filter({ hasText: /^CC BY 4\.0$/ })).toBeVisible();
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

  await expectProjectDownloads(page, clip, parts);
  await expect(page.getByText("Workshop Library", { exact: true })).toBeVisible();
  await page.goBack();
  await expect(saved).toBeFocused();
  await expect(page.getByRole("searchbox", { name: "Search projects" })).toHaveValue("workshop cable");
  await page.goForward();
  await expect(page).toHaveURL(detail);
  await expect(page.getByRole("heading", { name: "Workshop cable clip" })).toBeFocused();
});

const listing = "https://www.printables.com/model/987-fixture-wall-hook";
const preview = "https://imgs.search.brave.com/fixture-wall-hook";
const untitled = {
  name: "untitled.3mf",
  mimeType: "model/3mf",
  buffer: Buffer.from(
    zipSync({
      "[Content_Types].xml": parts["[Content_Types].xml"],
      "_rels/.rels": parts["_rels/.rels"],
      "3D/3dmodel.model": strToU8('<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"/>'),
    }),
  ),
};

const printables = { name: "Printables", domain: "printables.com", url: listing, thumbnail: preview, profile: "" };

async function findWallHook(page: Page, title: string, site = printables) {
  await signIn(page);
  // A page route would miss the first navigation of the new listing tab.
  const origin = new URL(page.url()).origin;
  const requests: string[] = [];
  await page.context().route(
    (url) => url.origin !== origin,
    (route) => {
      const url = route.request().url();
      requests.push(url);
      if (url === site.url.split("#")[0]) return route.fulfill({ contentType: "text/html", body: "Listing" });
      if (url === preview) return route.fulfill({ contentType: "image/png", body: cover });
      return route.abort();
    },
  );
  await page.route("**/api/projects/discover/settings", (route) =>
    route.fulfill({
      json: {
        providers: [{ id: "brave", name: "Brave Search", has_api_key: true, key_needs_replacement: false }],
        credentials_available: true,
        communities: [{ domain: site.domain, name: site.name, custom: false }],
      },
    }),
  );
  await page.route("**/api/projects/discover/search", (route) =>
    route.fulfill({
      json: {
        partial: false,
        next_page: null,
        results: [
          {
            title,
            url: site.url,
            domain: site.domain,
            listing_profile_id: site.profile || undefined,
            snippet: "Fits a narrow wall rail.",
            thumbnail_url: site.thumbnail,
          },
        ],
      },
    }),
  );
  await page.goto("/projects/");
  const search = page.getByRole("searchbox", { name: "Search model sites" });
  await search.fill("wall hook");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  const result = page.getByRole("article", { name: title });
  const trigger = result.getByRole("button", { name: "Import this model" });
  const dialog = page.getByRole("dialog", { name: `Import from ${site.name}` });
  await expect(trigger).toBeVisible();
  return { search, trigger, dialog, requests };
}

test("saving a private Discover link transfers only text and never opens the listing", async ({ page }) => {
  const title = "Bookmark wall hook";
  const { requests } = await findWallHook(page, title, {
    ...printables,
    thumbnail: `https://www.printables.com/untrusted.png`,
  });
  const imports: string[] = [];
  page.on("request", (req) => {
    if (req.method() === "POST" && req.url().includes("/api/projects/library")) imports.push(req.url());
  });
  await page.getByRole("link", { name: "Save a link only" }).click();
  await expect(page.getByLabel("Address", { exact: true })).toHaveValue(listing);
  await expect(page.getByLabel("Title", { exact: true })).toHaveValue(title);
  await page.getByRole("button", { name: "Save link", exact: true }).click();
  await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
  expect(requests).toEqual([]);
  expect(imports).toEqual([]);
});

test("MakerWorld keeps the profile link and only visits the site on a user action", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 700 });
  const model = "https://makerworld.com/en/models/4321-clip";
  const url = `${model}#profileId-8765`;
  const site = { name: "MakerWorld", domain: "makerworld.com", url, thumbnail: `${model}/image.png`, profile: "8765" };
  const { trigger, dialog, requests } = await findWallHook(page, "Fixture profile", site);
  expect(requests).toEqual([]);
  const opened = page.context().waitForEvent("page");
  await trigger.click();
  const tab = await opened;
  await expect(tab).toHaveURL(url);
  await tab.close();
  await expect(dialog.getByText("Fixture profile · Profile 8765")).toBeVisible();
  await expect(dialog.getByRole("link", { name: "Open MakerWorld" })).toHaveAttribute("href", url);
  await expect(dialog.getByText(/permission to store/)).toHaveCount(0);
  const zone = dialog.getByRole("group", { name: "Design files" });
  await zone.drop({ data: { "text/uri-list": url } });
  await expect(dialog.getByRole("alert")).toHaveAttribute("data-error", "no_files");
  await zone.drop({ files: clipFile("community.3mf") });
  await expect(dialog.getByText(url, { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Save to Library" }).click();
  await expect(page.getByRole("link", { name: "View on MakerWorld" })).toHaveAttribute("href", url);
  await page.reload();
  await page.getByLabel("Attribution for community.3mf, revision 1", { exact: true }).click();
  await expect(page.getByRole("row", { name: "Creator Unknown Workshop Fixtures" })).toBeVisible();
  await expect(page.getByRole("row", { name: "Profile author Unknown Workshop Profiles" })).toBeVisible();
  await expect(page.getByRole("row", { name: "License Unknown CC BY 4.0" })).toBeVisible();
  const back = page.getByRole("link", { name: "Open listing on MakerWorld" });
  await expect(back).toHaveAttribute("href", url);
  expect(requests).toEqual([model]);
  const returning = page.context().waitForEvent("page");
  await back.click();
  const original = await returning;
  await expect(original).toHaveURL(url);
  expect(await original.evaluate(() => [window.opener, document.referrer])).toEqual([null, ""]);
  expect(requests).toEqual([model, model]);
});

async function expectImportedWallHook(page: Page, title: string) {
  await expect(page).toHaveURL(/\/library\/[^/]+$/);
  await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: untitled.name, exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "View on Printables" })).toHaveAttribute("href", listing);
}

test("dropping a Discover 3MF keeps its listing and retries a lost response without a duplicate", async ({ page }) => {
  const title = "Fixture wall hook";
  const { trigger, dialog } = await findWallHook(page, title);
  const opened = page.context().waitForEvent("page");
  await trigger.click();
  const tab = await opened;
  await expect(tab).toHaveURL(listing);
  expect(await tab.evaluate(() => window.opener === null)).toBe(true);
  expect(await tab.evaluate(() => document.referrer)).toBe("");
  await tab.close();

  await expect(page).toHaveURL("/projects/");
  await expect(dialog).toBeVisible();
  expect(await dialog.evaluate((element) => element.matches(":modal"))).toBe(true);
  await expect(dialog.getByRole("link", { name: "Open Printables" })).toHaveAttribute("href", listing);

  const zone = dialog.getByRole("group", { name: "Design files" });
  await expect(dialog.getByRole("button", { name: "Choose files" })).toBeEnabled();
  await zone.drop({ data: { "text/uri-list": listing } });
  await expect(dialog.getByRole("alert")).toHaveAttribute("data-error", "no_files");
  const firstSaveStatus = await loseFirstSaveResponse(
    page,
    async () => {
      await expect(dialog.getByRole("status")).toBeVisible();
      await page.keyboard.press("Escape");
      await page.keyboard.press("Escape");
      await expect(dialog).toBeVisible();
    },
    "**/api/projects/library/grouped",
  );
  let firstLookup = true;
  await page.route("**/api/projects/library/receipts/*", async (route) => {
    if (!firstLookup) return route.continue();
    firstLookup = false;
    await route.abort();
  });
  await zone.drop({ files: untitled });
  const save = dialog.getByRole("button", { name: "Save to Library" });
  await expect(save).toBeEnabled();
  expect(firstSaveStatus().uploads).toBe(0);
  await save.click();
  const retry = dialog.getByRole("button", { name: "Check receipt" });
  await expect(retry).toBeVisible();
  expect(firstSaveStatus().status).toBe(201);
  await page.keyboard.press("Escape");
  const resume = page.getByRole("button", { name: "Resume import" });
  await expect(resume).toBeFocused();
  await resume.click();
  await expect(retry).toBeVisible();
  await retry.click();

  await expectImportedWallHook(page, title);
  expect(firstSaveStatus()).toEqual({ status: 201, uploads: 1, receipts: 1 });
  await expect(page.getByText("Fits a narrow wall rail.")).toBeVisible();
  const image = page.getByRole("img", { name: `Cover for ${title}` });
  await expect(image).toHaveAttribute("src", preview);
  await expect(image).toHaveJSProperty("naturalWidth", 1);
  await expectProjectDownloads(page, untitled, unzipSync(untitled.buffer));

  await page.goto("/projects/library");
  await expect(page.getByRole("link", { name: title, exact: true })).toHaveCount(1);
});

test("Escape returns to the Discover result for a keyboard file import", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 700 });
  const title = "Fixture double wall hook";
  const { search, trigger, dialog } = await findWallHook(page, title);
  await trigger.press("Enter");
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(trigger).toBeFocused();
  await expect(search).toHaveValue("wall hook");

  await page.keyboard.press("Enter");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Choose files" })).toBeEnabled();
  await dialog.getByLabel("Choose files", { exact: true }).dispatchEvent("cancel", { bubbles: true });
  await expect(dialog).toBeVisible();
  const choosing = page.waitForEvent("filechooser");
  await dialog.getByRole("button", { name: "Choose files" }).press("Enter");
  await (await choosing).setFiles(untitled);
  const save = dialog.getByRole("button", { name: "Save to Library" });
  await expect(save).toBeEnabled();
  await save.press("Enter");
  await expectImportedWallHook(page, title);
});

test("Discover imports a server Inbox file with its listing and no local file chooser", async ({ page }) => {
  const hook = { name: "hook.3mf", buffer: await readFile(new URL("./fixtures/inbox/hook.3mf", import.meta.url)) };
  const title = "Inbox wall hook";
  const { trigger, dialog } = await findWallHook(page, title);
  const opened = page.context().waitForEvent("page");
  await trigger.click();
  await (await opened).close();
  await dialog.getByRole("button", { name: "Choose from Inbox" }).click();
  const choose = dialog.getByRole("button", { name: "Select hook.3mf", exact: true });
  await expect(choose).toBeEnabled();
  await choose.click();
  await expect(dialog.getByText(/already on the server/)).toBeVisible();
  await dialog.getByRole("button", { name: "Save to Library" }).click();
  await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "View on Printables" })).toHaveAttribute("href", listing);
  await expectProjectDownloads(page, hook, unzipSync(untitled.buffer));
});

test("correcting a rejected title preserves the Inbox file and listing", async ({ page }) => {
  await signIn(page);
  await page.goto("/projects/library/import?source=listing");
  await page.getByRole("button", { name: "Choose from Inbox" }).click();
  await page.getByRole("button", { name: "Select hook.3mf" }).click();
  await page.getByLabel("Original listing URL", { exact: true }).fill(listing);
  const title = page.getByLabel("Project name", { exact: true });
  await title.fill("x".repeat(4097));
  const save = page.getByRole("button", { name: "Save project", exact: true });
  const answered = page.waitForResponse(
    (response) =>
      response.request().method() === "POST" && new URL(response.url()).pathname.split("/").includes("library"),
  );
  await save.click();
  expect((await answered).status()).toBe(422);
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByText("hook.3mf", { exact: true })).toBeVisible();
  await title.fill("Corrected Inbox hook");
  await save.click();
  await expect(page.getByRole("heading", { name: "Corrected Inbox hook" })).toBeVisible();
  await expect(page.getByRole("link", { name: "View on Printables" })).toHaveAttribute("href", listing);
});

async function importClip(page: Page, filename: string, title: string) {
  await signIn(page);
  await page.goto("/projects/library/import?source=listing");
  const clip = clipFile(filename);
  await page.getByLabel("3MF file", { exact: true }).setInputFiles(clip);
  await page.getByLabel("Project name", { exact: true }).fill(title);
  await page.getByLabel("Original listing URL", { exact: true }).fill(listing);
  await page.getByRole("button", { name: "Save project", exact: true }).click();
  await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
  return clip;
}

function clipMesh(width: number) {
  return {
    name: "clip.obj",
    mimeType: "model/obj",
    buffer: Buffer.from(`v 0 0 0\r\nv ${width} 0 0\r\nv 0 8 0\r\nf 1 2 3\r\n`),
  };
}

type MeshRevision = { number: number; parent: number | null; mesh: ReturnType<typeof clipMesh> };

async function saveMesh(page: Page, { number, parent, mesh }: MeshRevision) {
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

test("adding a file and branching from an earlier revision keeps each exact download", async ({ page }) => {
  await importClip(page, "branch-clip.3mf", "Clip with branches");
  const files = page.getByRole("region", { name: "Files", exact: true });
  const revisions = [
    { number: 1, parent: null, mesh: clipMesh(10) },
    { number: 2, parent: 1, mesh: clipMesh(12) },
    { number: 3, parent: 2, mesh: clipMesh(14) },
    { number: 4, parent: 2, mesh: clipMesh(16) },
  ];
  for (const revision of revisions) await saveMesh(page, revision);

  await page.reload();
  await expect(files.getByText("2 files", { exact: true })).toBeVisible();
  for (const { number, parent, mesh } of revisions) {
    if (parent !== null) await expect(files.getByText(`Revision ${number} · From revision ${parent}`)).toBeVisible();
    const file = await download(page, `Download ${mesh.name}, revision ${number}`);
    expect(file.suggestedFilename()).toBe(mesh.name);
    expect(await buffer(await file.createReadStream())).toEqual(mesh.buffer);
  }
});

test("a second profile stays separate when a renamed download updates the first", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const original = await importClip(page, "compare.3mf", "Separate profile histories");
  const files = page.getByRole("region", { name: "Files", exact: true });
  const source = "https://makerworld.com/en/models/123-clip#profileId-77";
  await files.getByRole("button", { name: "Add file", exact: true }).click();
  const add = page.getByRole("dialog", { name: "Add file" });
  await add.getByLabel("Project file", { exact: true }).setInputFiles(original);
  await add.getByLabel("Listing URL (optional)").fill(source);
  await expect(add.getByText(/same bytes/i)).toBeVisible();
  await expect(add.getByText(/create a separate file/i)).toBeVisible();
  await add.getByRole("button", { name: "Add file", exact: true }).click();
  await expect(files.getByText("2 files", { exact: true })).toBeVisible();
  const first = files.getByRole("group", { name: "compare.3mf, revision 1", exact: true }).filter({
    has: page.getByRole("link", { name: "Download original" }),
  });
  await first.getByRole("button", { name: /Save revision from/ }).click();
  const edit = page.getByRole("dialog", { name: "Save revision" });
  const updated = clipFile("updated.3mf");
  await edit.getByLabel("Project file", { exact: true }).setInputFiles(updated);
  const address = edit.getByLabel("Listing URL (optional)");
  await expect(address).toHaveValue("");
  await address.fill(listing);
  await expect(edit.getByText(/same listing.*chosen parent/i)).toBeVisible();
  await edit.getByRole("button", { name: "Save revision", exact: true }).click();
  await expect(files.getByText("Revision 2 · From revision 1")).toBeVisible();
  await page.reload();
  await expect(files.getByText("2 files", { exact: true })).toBeVisible();
  const sibling = files.getByRole("group", { name: "compare.3mf, revision 1", exact: true }).filter({
    has: page.getByRole("link", { name: "Download compare.3mf, revision 1" }),
  });
  await sibling.getByLabel("Attribution for compare.3mf, revision 1", { exact: true }).click();
  await expect(sibling.getByRole("link", { name: "Open listing on MakerWorld" })).toHaveAttribute("href", source);
  const latest = files.getByRole("group", { name: "updated.3mf, revision 2", exact: true });
  await latest.getByLabel("Attribution for updated.3mf, revision 2", { exact: true }).click();
  await expect(latest.getByRole("link", { name: "Open listing on Printables" })).toHaveAttribute("href", listing);
  await expect(latest.getByText("Embedded profile: Two-material cable clip")).toBeVisible();
  const saved = await download(page, "Download updated.3mf, revision 2");
  expect(await buffer(await saved.createReadStream())).toEqual(updated.buffer);
  const old = await download(page, "Download original");
  expect(await buffer(await old.createReadStream())).toEqual(original.buffer);
});

test("a snapshot exports and restores the exact saves without rewinding the working project", async ({ page }) => {
  const plate = await importClip(page, "checkpoint.3mf", "Clamp prototype");
  const originalUrl = page.url();
  const early = clipMesh(11);
  await saveMesh(page, { number: 1, parent: null, mesh: early });
  const toggle = page.getByRole("button", { name: "Snapshots", exact: true });
  await toggle.click();
  const panel = page.getByRole("region", { name: "Snapshots", exact: true });
  await panel.getByLabel("Snapshot name").fill("Test fit");
  await panel.getByLabel("Snapshot notes").fill("First clamp");
  await panel.getByRole("button", { name: "Create snapshot" }).click();
  await expect(panel.getByRole("heading", { name: "Test fit" })).toBeVisible();
  await panel.getByRole("button", { name: "Mark as release" }).click();
  await expect(panel.getByText("Release", { exact: true })).toBeVisible();
  await toggle.click();
  const late = clipMesh(24);
  await saveMesh(page, { number: 2, parent: 1, mesh: late });
  await page.reload();
  await toggle.click();
  await panel.getByRole("button", { name: "View snapshot Test fit" }).click();
  await panel.getByLabel("Compare with").selectOption({ label: "Current project" });
  const changes = panel.getByRole("region", { name: "Changes" });
  await expect(changes.getByText(/Changed: clip\.obj, revision 1 .* → clip\.obj, revision 2/)).toBeVisible();

  const archive = await download(page, "Download ZIP");
  const zip = unzipSync(await buffer(await archive.createReadStream()));
  const manifest = JSON.parse(Buffer.from(required(zip["project.json"], "project.json in the ZIP")).toString());
  expect(manifest).toMatchObject({ name: "Test fit", description: "First clamp", release: true });
  expect(manifest.files).toHaveLength(2);
  for (const file of [early, plate]) {
    const entry = manifest.files.find((item: { file_name: string }) => item.file_name === file.name);
    expect(Buffer.from(required(zip[entry.path], `${entry.path} in the ZIP`))).toEqual(file.buffer);
  }
  await panel.getByRole("button", { name: "Restore as new project" }).click();
  await panel.getByLabel("New project title").fill("Clamp fork");
  await panel.getByRole("button", { name: "Confirm restore" }).click();
  await panel.getByRole("link", { name: "Open restored project" }).click();
  await expect(page.getByRole("heading", { name: "Clamp fork" })).toBeVisible();
  expect(page.url()).not.toBe(originalUrl);
  await expect(page.getByRole("link", { name: "Download clip.obj, revision 2" })).toHaveCount(0);
  const restored = await download(page, "Download clip.obj, revision 1");
  expect(await buffer(await restored.createReadStream())).toEqual(early.buffer);
  await page.goto(originalUrl);
  const latest = await download(page, "Download clip.obj, revision 2");
  expect(await buffer(await latest.createReadStream())).toEqual(late.buffer);
});

async function addRepresentation(page: Page, name: string, model: string, source?: string) {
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

async function renameClamp(page: Page) {
  await page.getByRole("button", { name: "Rename Model 1" }).click();
  await page.getByRole("textbox", { name: "Model name" }).fill("Clamp");
  await page.getByRole("button", { name: "Save name" }).click();
  await expect(page.getByRole("region", { name: "Clamp", exact: true })).toBeVisible();
}

async function downloadManifest(page: Page) {
  const file = await download(page, "Download project.json");
  expect(file.suggestedFilename()).toBe("project.json");
  const projectId = new URL(page.url()).pathname.split("/").at(-1);
  expect(new URL(file.url()).pathname).toBe(`/api/projects/library/${projectId}/project.json`);
  const manifest = JSON.parse((await buffer(await file.createReadStream())).toString());
  expect(manifest).toMatchObject({ project_id: projectId, schema_version: 1 });
  expect(manifest.generation).toBeGreaterThan(0);
  return manifest;
}

test("an import publishes its working directory and keeps project.json current", async ({ page }) => {
  const clip = await importClip(page, "assembly.3mf", "Desk bracket");
  const panel = page.getByRole("region", { name: "Working directory" });
  await expect(panel.getByText(/^Projects\/Desk bracket \[[a-f0-9]{12}\]$/)).toBeVisible();
  await expect(panel.getByRole("status")).toHaveAttribute("data-state", "ready");
  const initial = await downloadManifest(page);
  expect(initial.files).toMatchObject([
    {
      id: expect.any(String),
      revision_id: expect.any(String),
      model_id: expect.any(String),
      path: "Plates/assembly.3mf",
      file_name: clip.name,
      kind: "print",
      size: clip.buffer.length,
      sha256: createHash("sha256").update(clip.buffer).digest("hex"),
      parent_revision_id: null,
      derivation: null,
    },
  ]);
  const plate = initial.files[0];
  await expect(page.getByRole("link", { name: "Download original" })).toHaveAttribute(
    "href",
    `/api/projects/library/${initial.project_id}/revisions/${plate.revision_id}/original`,
  );

  await renameClamp(page);
  await addRepresentation(page, "clip.obj", "Clamp");
  await addRepresentation(page, "print.gcode", "Project files", "assembly.3mf");
  const updated = await downloadManifest(page);
  expect(updated.generation).toBeGreaterThan(initial.generation);
  expect(updated.files).toHaveLength(3);
  expect(updated.files).toContainEqual(expect.objectContaining({ id: plate.id, revision_id: plate.revision_id }));
  expect(updated.files).toContainEqual(
    expect.objectContaining({ path: "Models/Clamp/clip.obj", kind: "mesh", model_id: plate.model_id }),
  );
  expect(updated.files).toContainEqual(
    expect.objectContaining({
      path: "Sliced/print.gcode",
      kind: "sliced",
      model_id: null,
      derivation: { revision_ids: [plate.revision_id], tool: "Workshop slicer 2.3", settings: "PETG · 0.2 mm" },
    }),
  );
});

test("trace a slice through a plate to two models after a later mesh revision", async ({ page }) => {
  await importClip(page, "assembly.3mf", "Two-part assembly");
  await renameClamp(page);
  await page.getByRole("button", { name: "New model" }).click();
  await page.getByRole("textbox", { name: "Model name" }).fill("Pin");
  await page.getByRole("button", { name: "Create model" }).click();
  await expect(page.getByRole("region", { name: "Pin", exact: true })).toBeVisible();
  await page.getByRole("combobox", { name: "Model for assembly.3mf" }).selectOption({ label: "Project files" });
  const shared = page.getByRole("region", { name: "Project files", exact: true });
  await expect(shared.getByRole("link", { name: "Download original" })).toBeVisible();
  await addRepresentation(page, "clip.obj", "Clamp");
  await addRepresentation(page, "pin.step", "Pin");
  await page.getByRole("button", { name: "Record inputs for assembly.3mf, revision 1" }).click();
  const dialog = page.getByRole("dialog", { name: "Record inputs" });
  await dialog.getByRole("checkbox", { name: /clip\.obj, revision 1/ }).check();
  await dialog.getByRole("checkbox", { name: /pin\.step, revision 1/ }).check();
  await dialog.getByRole("button", { name: "Record inputs", exact: true }).click();
  await expect(dialog).not.toBeVisible();
  await addRepresentation(page, "print.gcode", "Project files", "assembly.3mf");
  await saveMesh(page, { number: 2, parent: 1, mesh: clipMesh(15) });
  await page.reload();

  const group = (name: string) => page.getByRole("group", { name, exact: true });
  const slice = group("print.gcode, revision 1");
  const plate = group("assembly.3mf, revision 1");
  await expect(slice.getByText(/Workshop slicer 2\.3/)).toBeVisible();
  await expect(slice.getByText(/PETG · 0.2 mm/)).toBeVisible();
  await slice.getByRole("link", { name: /assembly\.3mf, revision 1/ }).click();
  await expect(plate).toBeFocused();
  const sources = plate.getByRole("group", { name: "Made from" });
  await expect(sources.getByRole("link", { name: /pin\.step, revision 1/ })).toBeVisible();
  await expect(sources.getByRole("link", { name: /clip\.obj, revision 2/ })).toHaveCount(0);
  await sources.getByRole("link", { name: /clip\.obj, revision 1/ }).click();
  const original = group("clip.obj, revision 1");
  await expect(original).toBeFocused();
  await expect(original.getByRole("link", { name: /assembly\.3mf, revision 1/ })).toBeVisible();
  await followHiddenInput(page);
});

async function followHiddenInput(page: Page) {
  const browser = page.getByRole("navigation", { name: "File browser" });
  await browser.getByRole("button", { name: "Folders" }).click();
  await browser.getByRole("searchbox", { name: "Find files" }).fill("Sliced/");
  await browser.getByRole("button", { name: /print\.gcode/ }).click();
  const mesh = page.getByRole("group", { name: "clip.obj, revision 1", exact: true });
  await expect(mesh).toHaveCount(0);
  await page.getByRole("button", { name: "Trace print.gcode, revision 1" }).click();
  const dialog = page.getByRole("dialog", { name: "Revision lineage" });
  const inputs = dialog.getByRole("list", { name: "Input chain" });
  await expect(inputs.getByRole("button", { name: /Follow .*clip\.obj, revision 2/ })).toHaveCount(0);
  await inputs.getByRole("button", { name: /Follow .*clip\.obj, revision 1/ }).click();
  await dialog.getByRole("button", { name: "Open in history" }).click();
  await expect(mesh).toBeFocused();
  await expect(mesh.getByRole("link", { name: "Download clip.obj, revision 1" })).toBeVisible();
}

test("browse published folders and preview saved mesh, print and text revisions", async ({ page }) => {
  await importClip(page, "fixture.3mf", "Preview fixture");
  await saveMesh(page, { number: 1, parent: null, mesh: clipMesh(10) });
  await addRepresentation(page, "print.gcode", "Project files", "fixture.3mf");
  const browser = page.getByRole("navigation", { name: "File browser" });
  await browser.getByRole("button", { name: "Folders" }).click();
  await expect(browser.getByRole("group", { name: "Plates" })).toBeVisible();
  await browser.getByRole("button", { name: /fixture\.3mf/ }).click();
  await previewMesh(page, "fixture.3mf", "4 triangles");
  await browser.getByRole("button", { name: /clip\.obj/ }).click();
  await previewMesh(page, "clip.obj", "1 triangle");
  await page.setViewportSize({ width: 390, height: 844 });
  await browser.getByRole("button", { name: /print\.gcode/ }).click();
  await page.getByRole("button", { name: "Preview print.gcode, revision 1" }).click();
  const dialog = page.getByRole("dialog", { name: "Preview print.gcode, revision 1" });
  await expect(dialog.getByRole("textbox", { name: "Revision text" })).toHaveValue("Sample print.gcode");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test("a photo preview uses local image bytes and the original download remains exact", async ({ page }) => {
  await importClip(page, "photo.3mf", "Assembly photos");
  await page.getByRole("button", { name: "Add file", exact: true }).click();
  const add = page.getByRole("dialog", { name: "Add file" });
  await add.getByLabel("Project file", { exact: true }).setInputFiles({
    name: "assembly.png",
    mimeType: "image/png",
    buffer: cover,
  });
  await add.getByRole("button", { name: "Add file", exact: true }).click();
  const name = "Preview assembly.png, revision 1";
  await page.getByRole("button", { name }).click();
  const dialog = page.getByRole("dialog", { name });
  const image = dialog.getByRole("img", { name: "assembly.png" });
  await expect(image).toHaveAttribute("src", /^blob:/);
  await expect(image).toHaveJSProperty("naturalWidth", 1);
  await dialog.getByRole("button", { name: "Close", exact: true }).click();
  const saved = await download(page, "Download assembly.png, revision 1");
  expect(await buffer(await saved.createReadStream())).toEqual(cover);
});

async function previewMesh(page: Page, file: string, count: string) {
  const name = `Preview ${file}, revision 1`;
  const trigger = page.getByRole("button", { name, exact: true });
  await trigger.click();
  const dialog = page.getByRole("dialog", { name });
  await expect(dialog.getByText(count, { exact: false })).toBeVisible();
  const mesh = dialog.getByRole("img", { name: `3D preview of ${file}` });
  const before = await mesh.screenshot();
  await dialog.getByRole("button", { name: "Rotate left" }).click();
  await expect.poll(async () => before.equals(await mesh.screenshot())).toBe(false);
  await dialog.getByRole("button", { name: "Close", exact: true }).click();
  await expect(trigger).toBeFocused();
}

/** The id of the project whose page is open. */
function projectIdOf(page: Page) {
  return new URL(page.url()).pathname.split("/").at(-1) ?? "";
}

// Only touch the disposable test drive from e2e/compose.yaml, never a host
// path. Pass the editor's bytes on stdin, not through a shell.
function editOnTestDrive(directory: string, projectId: string, content: Buffer) {
  // The folder is named for the project's title and the first six bytes of its id.
  expect(directory).toBe(`Projects/Clip to move [${projectId.replaceAll("-", "").slice(0, 12)}]`);
  const container = `${process.env["COMPOSE_PROJECT_NAME"] ?? "prism3d-e2e"}-projects-1`;
  const mounts = execFileSync("docker", ["inspect", "--format", "{{json .HostConfig.Tmpfs}}", container]);
  expect(JSON.parse(mounts.toString())).toHaveProperty("/mnt/archive");
  const path = `/mnt/archive/${directory}/Models/Model 1/clip.obj`;
  execFileSync("docker", ["exec", "-i", container, "tee", path], { input: content });
  execFileSync("docker", ["exec", container, "touch", "-d", "1 minute ago", path]);
}

async function reviewExternalEdit(page: Page) {
  await addRepresentation(page, "clip.obj", "Model 1");
  const working = page.getByRole("region", { name: "Working directory" });
  const directory = await working.getByText(/^Projects\//).textContent();
  const edited = clipMesh(28).buffer;
  editOnTestDrive(directory ?? "", projectIdOf(page), edited);
  await page.reload();
  const changes = page.getByRole("region", { name: "External changes" });
  const row = changes.getByRole("group", { name: "Models/Model 1/clip.obj", exact: true });
  await expect(row).toBeVisible();
  await expect(page.getByRole("link", { name: "Download clip.obj, revision 2" })).toHaveCount(0);
  await row.getByRole("button", { name: "Save revision", exact: true }).click();
  await expect(page.getByText(/External edit/).first()).toBeVisible();
  await expect(changes.getByText("No external changes.")).toBeVisible();
  const second = await download(page, "Download clip.obj, revision 2");
  expect(await buffer(await second.createReadStream())).toEqual(edited);
  const first = await download(page, "Download clip.obj, revision 1");
  expect(await buffer(await first.createReadStream())).toEqual(Buffer.from("Sample clip.obj"));
  await captureExternalEdit(page, directory ?? "");
}

async function expectNoRevisionPolicyEditor(page: Page) {
  const policy = { name: "Revision policies", exact: true, includeHidden: true };
  await expect(page.getByRole("button", policy)).toHaveCount(0);
  await expect(page.getByRole("form", policy)).toHaveCount(0);
}

async function saveCapturePolicy(page: Page, projectId: string) {
  await page.goto("/settings?category=projects");
  const categories = page.getByRole("navigation", { name: "Settings categories" });
  await expect(categories.getByRole("link", { name: "Library", exact: true })).toHaveAttribute("aria-current", "page");

  const trigger = page.getByRole("button", { name: "Revision policies", exact: true });
  await trigger.click();
  const editor = page.getByRole("form", { name: "Revision policies", exact: true });
  const scope = editor.getByRole("combobox", { name: "Policy scope", exact: true });
  await scope.focus();
  await page.keyboard.press("Shift+Tab");
  await expect(trigger).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(scope).toBeFocused();
  await scope.selectOption({ label: "Project" });

  const project = editor.getByRole("combobox", { name: "Project", exact: true });
  await project.selectOption(projectId);
  await expect(project).toHaveValue(projectId);
  await editor.getByRole("combobox", { name: "File kind" }).selectOption("mesh");
  await editor.getByRole("combobox", { name: "Capture" }).selectOption("every");
  await editor.getByRole("combobox", { name: "Retention" }).selectOption("last");
  await editor.getByRole("spinbutton", { name: /Amount/ }).fill("1");
  await editor.getByRole("combobox", { name: "History display" }).selectOption("sessions");
  const saved = page.waitForResponse(
    (response) =>
      response.request().method() !== "GET" &&
      new URL(response.url()).pathname.split("/").includes("revision-policies"),
  );
  await editor.getByRole("button", { name: "Save policy" }).click();
  expect((await saved).status()).toBe(200);
  await expect(editor.getByRole("status", { name: "Policy saved.", exact: true })).toBeVisible();
  await expect(editor.getByRole("status", { name: "Policy source" })).toHaveAttribute("data-source", "project");
  expect(await editor.evaluate((form) => form.scrollWidth - form.clientWidth)).toBeLessThanOrEqual(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
}

async function captureExternalEdit(page: Page, directory: string) {
  const detail = page.url();
  const projectId = projectIdOf(page);
  const desktop = page.viewportSize() ?? { width: 1280, height: 720 };
  await expectNoRevisionPolicyEditor(page);
  await page.goto("/projects/library");
  await expect(page.getByRole("link", { name: "Clip to move", exact: true })).toBeVisible();
  await expectNoRevisionPolicyEditor(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await expectNoRevisionPolicyEditor(page);
  await saveCapturePolicy(page, projectId);

  await page.goto(detail);
  const files = page.getByRole("region", { name: "Files", exact: true });
  await expect(files.getByRole("button", { name: "Add file", exact: true })).toBeVisible();
  await expectNoRevisionPolicyEditor(page);
  await page.setViewportSize(desktop);

  const changes = page.getByRole("region", { name: "External changes" });
  await expect(changes.getByRole("button", { name: "Scan again" })).toBeEnabled();
  await expect(changes.getByText(/Automatic capture is on/)).toBeVisible();
  const third = clipMesh(34).buffer;
  editOnTestDrive(directory, projectId, third);
  await page.reload();
  const captured = page.getByRole("group", { name: "clip.obj, revision 3", exact: true });
  await expect(captured.getByText(/Captured automatically/)).toBeVisible();
  const previous = page.getByRole("group", { name: "clip.obj, revision 2", exact: true });
  await expect(previous.getByText(/Outside policy/)).toBeVisible();
  await previous.getByRole("button", { name: /Pin clip.obj/ }).click();
  await expect(previous.getByText(/Protected/)).toBeVisible();
  const saved = await download(page, "Download clip.obj, revision 3");
  expect(await buffer(await saved.createReadStream())).toEqual(third);
}

test("a filesystem becomes the default, then an explicit move enables external editing", async ({ page }) => {
  const clip = await importClip(page, "move-clip.3mf", "Clip to move");
  const detail = page.url();

  await page.goto("/settings?category=projects");
  const storage = page.getByRole("region", { name: "Storage locations" });
  await storage.getByRole("button", { name: "Add location" }).click();
  const add = page.getByRole("dialog", { name: "Connect a storage location" });
  await add.getByRole("button", { name: "Filesystem" }).click();
  await add.getByRole("textbox", { name: "Name", exact: true }).fill("Design Archive");
  await add.getByRole("combobox", { name: "Server folder" }).selectOption("Test drive");
  await add.getByRole("button", { name: "Test and save" }).click();
  const archive = storage.getByRole("group", { name: "Design Archive" });
  await archive.getByRole("button", { name: "Make default" }).click();
  await expect(archive.getByText("Default", { exact: true })).toBeVisible();
  await page.goto("/projects/library/import?source=listing");
  const target = page.getByRole("combobox", { name: "Save to" });
  // The chosen location is named first, then what marks it, such as being the default.
  await expect
    .poll(async () => (await target.locator("option:checked").textContent())?.split(" · ")[0])
    .toBe("Design Archive");
  const archiveId = await target.inputValue();

  await page.goto(detail);
  await expect(page.getByText("Workshop Library", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Move project" }).click();
  const move = page.getByRole("dialog", { name: "Move project?" });
  await move.getByRole("combobox", { name: "To" }).selectOption(archiveId);
  await move.getByRole("button", { name: "Move project" }).click();
  await expect(move).toBeHidden();
  await expect(page.getByText("Design Archive", { exact: true })).toBeVisible();
  await expect(page).toHaveURL(detail);
  await page.reload();
  await expect(page.locator('img[src$="/cover"]')).toHaveJSProperty("naturalWidth", 1);
  await expectProjectDownloads(page, clip, parts);
  await reviewExternalEdit(page);
});
