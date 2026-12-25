import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { buffer } from "node:stream/consumers";
import { expect, type Page, type Response } from "@playwright/test";
import { strToU8, unzipSync, zipSync } from "fflate";
import { ownerSandbox, test } from "./owner-session";
import {
  addRepresentation,
  clipFile,
  clipMesh,
  cover,
  download,
  expectProjectDownloads,
  importClip,
  listing,
  parts,
} from "./projects-owner-files";
import { required } from "./required";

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
  await page.goto("/workspace");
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
  await expect.poll(() => firstSaveStatus().status, { timeout: 20_000 }).toBe(201);
  await expect(page.getByRole("alert")).toBeVisible();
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
  // Block external traffic before opening Projects; a page route would miss the first request from a listing tab.
  const origin = ownerSandbox().baseURL;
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
  try {
    expect(requests).toEqual([]);
    expect(imports).toEqual([]);
  } finally {
    // The signed-in owner is shared with the two-item My Designs ordering scenario.
    const remove = page.getByRole("button", { name: "Remove", exact: true });
    await remove.click();
    await expect(page.getByRole("heading", { name: "Remove from My Designs?" })).toBeVisible();
    await remove.click();
    await expect(page.getByRole("heading", { name: "Workspace", exact: true })).toBeVisible();
  }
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
  await expect.poll(() => firstSaveStatus().status, { timeout: 20_000 }).toBe(201);
  await expect(retry).toBeVisible();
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

test("adding a file and branching from an earlier revision keeps each exact download", async ({ page }, info) => {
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

  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ colorScheme: "light" });
  const browser = files.getByRole("navigation", { name: "File browser" });
  await browser.getByRole("button", { name: "Branched", exact: true }).click();
  await browser.getByRole("button", { name: /clip\.obj/ }).click();
  const map = files.getByRole("navigation", { name: "Revision map for clip.obj" });
  await page.evaluate(() => document.fonts.ready);
  await map.screenshot({ path: info.outputPath("revision-map.png") });
  await map.getByRole("link", { name: "Revision 3, from 2, tip" }).click();
  await expect(files.getByRole("group", { name: "clip.obj, revision 3", exact: true })).toBeFocused();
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
  const [restoredProject] = await Promise.all([
    page.waitForResponse(
      (response) =>
        response.request().method() === "POST" && /\/snapshots\/[^/]+\/restore$/.test(new URL(response.url()).pathname),
    ),
    panel.getByRole("button", { name: "Confirm restore" }).click(),
  ]);
  expect(restoredProject.status()).toBe(201);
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
