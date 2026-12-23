import { readFile } from "node:fs/promises";
import { buffer } from "node:stream/consumers";
import { expect, type Locator, type Page } from "@playwright/test";
import { unzipSync, zipSync } from "fflate";
import { test } from "./owner-session";
import { required } from "./required";

const chooser = "/library/import";
const grouped = "/api/projects/library/grouped";

async function openChooser(page: Page) {
  await page.goto("/library");
  await expect(page.getByRole("link", { name: "Projects", exact: true })).toHaveAttribute("aria-current", "page");
  const add = page.getByRole("link", { name: "Add to Library", exact: true });
  await expect(add).toHaveAttribute("href", chooser);
  await add.click();
  await expect(page).toHaveURL(chooser);
  await expect(page.getByRole("heading", { name: "Add to Library", exact: true })).toBeVisible();

  // Watch all upload destinations, including the old listing and single-file routes.
  const writes: string[] = [];
  page.on("request", (request) => {
    if (["POST", "PUT", "PATCH"].includes(request.method())) {
      writes.push(`${request.method()} ${new URL(request.url()).pathname}`);
    }
  });
  return writes;
}

async function reviewGroup(page: Page, initial: string) {
  await expect(page.getByRole("heading", { name: "Save files to Library", exact: true })).toBeVisible();
  await page.getByRole("combobox", { name: "Initial file", exact: true }).selectOption({ label: initial });
}

type Credit = {
  Creator: string;
  "Original listing URL": string;
  License: string;
  "Profile author"?: string;
  "License URL"?: string;
};

const fields = ["Creator", "Original listing URL", "License", "Profile author", "License URL"] as const;

async function editCredit(page: Page, name: string, credit: Partial<Credit>) {
  const file = page.getByRole("group", { name, exact: true });
  await file.getByText("Edit details", { exact: true }).click();
  for (const [field, value] of Object.entries(credit)) {
    await file.getByRole("textbox", { name: field, exact: true }).fill(value);
  }
}

async function saveGroup(page: Page, writes: string[], title: string, count: number) {
  await page.getByLabel("Project name", { exact: true }).fill(title);
  const save = page.getByRole("button", { name: "Save to Library", exact: true });
  await expect(save).toBeEnabled();
  expect(writes).toEqual([]);
  const pending = page.waitForResponse((reply) => reply.request().method() === "POST" && reply.url().endsWith(grouped));
  await save.click();
  const response = await pending;
  expect(response.status()).toBe(201);
  const { project_id, entries } = await response.json();
  expect(entries).toHaveLength(count);
  await expect(page).toHaveURL(`/library/${project_id}`);
  await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
  // Opening the saved project can immediately scan its working directory.
  const scan = `POST /api/projects/library/${project_id}/external-changes/scan`;
  expect(writes.filter((request) => request !== scan)).toEqual([`POST ${grouped}`]);

  // A matching stem or even an identical filename must not turn a file into an edit.
  const history = await page.request.get(`/api/projects/library/${project_id}/files`);
  expect(history.ok()).toBe(true);
  const { files } = await history.json();
  expect(files).toHaveLength(count);
  for (const file of files) expect(file.revisions).toMatchObject([{ parent_revision_id: null }]);
  return entries;
}

type Original = {
  name: string;
  buffer: Buffer;
  credit?: Credit;
  initial?: boolean;
  region: "Model 1" | "Project files";
};

async function expectOriginal(page: Page, file: Original) {
  const label = `${file.name}, revision 1`;
  const download = page.getByRole("link", {
    name: file.initial ? "Download original" : `Download ${label}`,
    exact: true,
  });
  // Same-name ZIP members have the same row label, but only the initial save has the original link.
  const row = page
    .getByRole("region", { name: file.region, exact: true })
    .getByRole("group", { name: label, exact: true })
    .filter({ has: download });
  await row.getByLabel(`Attribution for ${label}`, { exact: true }).click();
  await expectCredit(row, file.credit);
  const link = row.getByRole("link", { name: /Open listing on/ });
  if (file.credit) await expect(link).toHaveAttribute("href", file.credit["Original listing URL"]);
  else await expect(link).toHaveCount(0);
  const pending = page.waitForEvent("download");
  await row.locator(download).click();
  const original = await pending;
  expect(original.suggestedFilename()).toBe(file.name);
  expect(await buffer(await original.createReadStream())).toEqual(file.buffer);
}

async function expectCredit(row: Locator, credit?: Credit) {
  for (const field of fields) {
    const name = field === "Original listing URL" ? "Source" : field;
    const claim = row.getByRole("row").filter({ has: row.page().getByRole("rowheader", { name, exact: true }) });
    // Compare the user-supplied column, not a matching value embedded in a 3MF.
    await expect(claim.getByRole("cell").first()).toHaveAccessibleName(credit?.[field] ?? "Unknown");
  }
}

test("a phone reviews device files together and chooses the initial design without uploading", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const writes = await openChooser(page);
  const mesh = {
    name: "Bracket.obj",
    mimeType: "model/obj",
    buffer: Buffer.from("v 0 0 0\r\nv 2 0 0\r\nv 0 2 0\r\nf 1 2 3\r\n"),
  };
  const step = {
    name: "bracket.step",
    mimeType: "application/octet-stream",
    buffer: Buffer.from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"),
  };
  const pin = { name: "pin.scad", mimeType: "text/plain", buffer: Buffer.from("cylinder(h=8, r=1);\n") };
  const input = page.getByLabel("Choose files", { exact: true });
  await expect(input).toHaveJSProperty("multiple", true);
  await input.setInputFiles([mesh, step, pin]);
  await reviewGroup(page, step.name);
  const designer = {
    Creator: "Bracket designer",
    "Original listing URL": "https://models.example.test/bracket",
    License: "CC BY 4.0",
  };
  const remixer = {
    Creator: "Mesh artist",
    "Original listing URL": "https://models.example.test/remix",
    License: "Personal use",
  };
  await editCredit(page, step.name, designer);
  await editCredit(page, mesh.name, remixer);
  await expect(page.getByRole("group", { name: pin.name, exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await saveGroup(page, writes, "Phone bracket kit", 3);
  await expectOriginal(page, { ...step, region: "Model 1", initial: true, credit: designer });
  await expectOriginal(page, { ...mesh, region: "Model 1", credit: remixer });
  await expectOriginal(page, { ...pin, region: "Project files" });
});

test("dropping a ZIP on desktop keeps same-name print profiles, credits and originals separate", async ({ page }) => {
  const writes = await openChooser(page);
  const pla = await readFile(new URL("./fixtures/inbox/hook.3mf", import.meta.url));
  const petg = Buffer.from(zipSync(unzipSync(pla), { comment: "PETG profile" }));
  const bundle = Buffer.from(zipSync({ "PLA/hook.3mf": pla, "PETG/hook.3mf": petg }));
  await page.getByRole("group", { name: "Design files", exact: true }).drop({
    files: { name: "profiles.zip", mimeType: "application/zip", buffer: bundle },
  });
  await reviewGroup(page, "PETG/hook.3mf");
  const plaCredit = {
    Creator: "PLA designer",
    "Original listing URL": "https://models.example.test/hook#pla",
    License: "CC BY-SA 4.0",
    "Profile author": "PLA workshop",
    "License URL": "https://models.example.test/terms/pla",
  };
  const petgCredit = {
    Creator: "PETG designer",
    "Original listing URL": "https://models.example.test/hook#petg",
    License: "Personal use",
    "Profile author": "PETG workshop",
    "License URL": "https://models.example.test/terms/petg",
  };
  await editCredit(page, "PLA/hook.3mf", plaCredit);
  await editCredit(page, "PETG/hook.3mf", petgCredit);
  const entries = await saveGroup(page, writes, "Hook print profiles", 2);
  expect(entries).toEqual(
    expect.arrayContaining([
      expect.objectContaining({ member: "PLA/hook.3mf" }),
      expect.objectContaining({ member: "PETG/hook.3mf" }),
    ]),
  );
  await expectOriginal(page, { name: "hook.3mf", buffer: petg, region: "Model 1", initial: true, credit: petgCredit });
  await expectOriginal(page, { name: "hook.3mf", buffer: pla, region: "Project files", credit: plaCredit });
});

test("one local design needs neither an initial file choice nor a listing", async ({ page }) => {
  const writes = await openChooser(page);
  const file = { name: "foot.scad", mimeType: "text/plain", buffer: Buffer.from("cube([4, 4, 1]);\n") };
  await page.getByLabel("Choose files", { exact: true }).setInputFiles(file);
  await expect(page.getByRole("heading", { name: "Save to Library", exact: true })).toBeVisible();
  await expect(page.getByRole("combobox", { name: "Initial file", exact: true })).toHaveCount(0);
  await saveGroup(page, writes, "Single foot", 1);
  await expectOriginal(page, { ...file, region: "Model 1", initial: true });
});

test("a license URL alone identifies a saved project without fetching the terms", async ({ page }) => {
  const writes = await openChooser(page);
  const terms = "https://licenses.example.test/hinge-terms";
  const requests: string[] = [];
  await page.context().route("https://licenses.example.test/**", (route) => {
    requests.push(route.request().url());
    return route.abort();
  });
  const file = { name: "hinge.scad", mimeType: "text/plain", buffer: Buffer.from("cube(5);") };
  await page.getByLabel("Choose files", { exact: true }).setInputFiles(file);
  await editCredit(page, file.name, { "License URL": terms });
  await saveGroup(page, writes, "Adjustable hinge", 1);
  await expect(page.getByRole("definition").filter({ hasText: terms })).toBeVisible();
  const savedProject = new URL(page.url()).pathname;
  await page.getByRole("link", { name: "Back to Library" }).click();
  const search = page.getByRole("searchbox", { name: "Search projects" });
  const result = page.getByRole("listitem").getByRole("link", { name: "Adjustable hinge", exact: true });
  await expect(result).toHaveAttribute("href", savedProject);
  await search.fill("terms-not-on-this-project");
  await expect(result).toHaveCount(0);
  await search.fill("hinge-terms");
  await expect(result).toHaveAttribute("href", savedProject);
  expect(requests).toEqual([]);
});

test("an earlier save starts an independent project with its original bytes, credit and source", async ({ page }) => {
  const writes = await openChooser(page);
  const original = { name: "handle.step", mimeType: "application/octet-stream", buffer: Buffer.from("original model") };
  await page.getByLabel("Choose files", { exact: true }).setInputFiles(original);
  await editCredit(page, original.name, {
    Creator: "Original maker",
    License: "CC BY",
    "Original listing URL": "https://models.example.test/handle",
  });
  const [initial] = await saveGroup(page, writes, "Handle source", 1);
  const source = new URL(page.url()).pathname;
  const projectId = required(source.split("/").at(-1), "project ID in the Library path");
  const later = await page.request.post(`/api/projects/library/${projectId}/files`, {
    headers: { "X-Prism3D-Upload": "1" },
    multipart: {
      save_id: crypto.randomUUID(),
      parent_revision_id: initial.revision_id,
      file: { ...original, buffer: Buffer.from("later model") },
    },
  });
  expect(later.status()).toBe(201);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(chooser);
  await page.getByRole("button", { name: "From a saved revision" }).click();
  await page.getByLabel("Source project").selectOption(projectId);
  await page.getByRole("combobox", { name: "Saved revision", exact: true }).selectOption(initial.revision_id);
  await page.getByLabel("Project name", { exact: true }).fill("Handle variant");
  await expect(page.getByRole("button", { name: "Save to Library" })).toBeEnabled();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  const pending = page.waitForResponse((res) => res.url().endsWith("/library/from-revision"));
  await page.getByRole("button", { name: "Save to Library" }).click();
  const response = await pending;
  expect(response.status()).toBe(201);
  expect(response.request().postDataJSON().source.revision_id).toBe(initial.revision_id);
  const receipt = await response.json();
  expect(receipt.project_id).not.toBe(projectId);
  await expect(page.getByRole("heading", { name: "Handle variant", exact: true })).toBeVisible();
  const link = page.getByRole("link", { name: "View source revision" });
  await expect(link).toHaveAttribute("href", `${source}#revision-${initial.revision_id}`);
  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download original", exact: true }).click();
  expect(await buffer(await (await download).createReadStream())).toEqual(original.buffer);
  await page.getByLabel("Attribution for handle.step, revision 1", { exact: true }).click();
  await page.getByText("Source credits (1)", { exact: true }).click();
  await expect(page.getByRole("cell", { name: "Original maker", exact: true })).toHaveCount(2);
  await link.click();
  await expect(page).toHaveURL(`${source}#revision-${initial.revision_id}`);
  await expect(page.getByRole("group", { name: "handle.step, revision 1", exact: true })).toBeVisible();
});

test("a lost grouped response opens the committed project from its receipt without resending", async ({ page }) => {
  const writes = await openChooser(page);
  let project = "";
  let attempts = 0;
  await page.route(grouped, async (route) => {
    attempts++;
    const reply = await route.fetch();
    expect(reply.status()).toBe(201);
    project = (await reply.json()).project_id;
    await route.abort();
  });
  const file = { name: "lost.step", mimeType: "application/octet-stream", buffer: Buffer.from("ISO-10303-21;") };
  await page.getByLabel("Choose files", { exact: true }).setInputFiles(file);
  const receipt = page.waitForResponse((r) => r.url().includes("/api/projects/library/receipts/"));
  expect(writes).toEqual([]);
  await page.getByRole("button", { name: "Save to Library" }).click();
  expect((await receipt).status()).toBe(200);
  await expect(page).toHaveURL(`/library/${project}`);
  expect(attempts).toBe(1);
  await expectOriginal(page, { ...file, region: "Model 1", initial: true });
});
