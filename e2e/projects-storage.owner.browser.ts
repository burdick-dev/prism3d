import { execFileSync } from "node:child_process";
import { buffer } from "node:stream/consumers";
import { expect, type Page } from "@playwright/test";
import { ownerRows, storage } from "./owner-database";
import { ownerSandbox, test } from "./owner-session";
import {
  addRepresentation,
  clipMesh,
  download,
  expectProjectDownloads,
  importClip,
  parts,
} from "./projects-owner-files";
import { required } from "./required";

const settings = "/settings?category=projects";

function verifyStorageLocation(id: string) {
  const locations = ownerRows(storage, (uuid) => `select ${uuid("id")} as id, name from storage_locations`);
  expect(locations).toContainEqual({ id: id.replaceAll("-", ""), name: "Design Archive" });
  console.log(`Verified managed Storage on ${process.env["PRISM3D_E2E_ENGINE"]}`);
}

/** The id of the project whose page is open in this sandbox. */
function projectIdOf(page: Page) {
  const { owner, baseURL } = ownerSandbox();
  const { origin, pathname } = new URL(page.url());
  const match = /^\/library\/([a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12})$/.exec(pathname);
  if (owner !== "projects" || origin !== baseURL || !match?.[1]) {
    throw new Error("Expected a Library project in the standalone Projects sandbox");
  }
  return match[1];
}

// Only touch the disposable drive in the Projects sandbox. Pass bytes on stdin, not through a shell.
function editOnTestDrive(directory: string, projectId: string, content: Buffer) {
  // The folder is named for the project's title and the first six bytes of its id.
  expect(directory).toBe(`Projects/Clip to move [${projectId.replaceAll("-", "").slice(0, 12)}]`);
  const project = required(process.env["COMPOSE_PROJECT_NAME"], "the randomly named sandbox");
  const format = "{{.Id}}\n{{json .Config.Labels}}\n{{json .HostConfig.Tmpfs}}";
  const [id, labels, mounts] = execFileSync(
    "docker",
    ["inspect", "--type", "container", "--format", format, `${project}-projects-1`],
    { encoding: "utf8", timeout: 10_000 },
  ).split("\n");
  const container = required(id, "Projects container ID");
  expect(JSON.parse(required(labels, "Compose labels"))).toMatchObject({
    "com.docker.compose.project": project,
    "com.docker.compose.service": "projects",
  });
  expect(JSON.parse(required(mounts, "Projects tmpfs mounts"))).toHaveProperty("/mnt/archive");
  const path = `/mnt/archive/${directory}/Models/Model 1/clip.obj`;
  execFileSync("docker", ["exec", "-i", container, "tee", path], { input: content, timeout: 10_000 });
  execFileSync("docker", ["exec", container, "touch", "-d", "1 minute ago", path], { timeout: 10_000 });
}

async function reviewExternalEdit(page: Page) {
  await addRepresentation(page, "clip.obj", "Model 1");
  const working = page.getByRole("region", { name: "Working directory" });
  const directory = (await working.getByText(/^Projects\//).textContent()) ?? "";
  const edited = clipMesh(28).buffer;
  editOnTestDrive(directory, projectIdOf(page), edited);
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
  await captureExternalEdit(page, directory);
}

async function expectNoRevisionPolicyEditor(page: Page) {
  const policy = { name: "Revision policies", exact: true, includeHidden: true };
  await expect(page.getByRole("button", policy)).toHaveCount(0);
  await expect(page.getByRole("form", policy)).toHaveCount(0);
}

async function saveCapturePolicy(page: Page, projectId: string) {
  await page.goto(settings);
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

test.afterEach(async ({ page }) => {
  // The storage default is shared across the real owner database, unlike the project policy.
  await page.goto(settings);
  const original = page
    .getByRole("region", { name: "Storage locations" })
    .getByRole("group", { name: "Workshop Library" });
  const makeDefault = original.getByRole("button", { name: "Make default" });
  await expect(original).toBeVisible();
  if (await makeDefault.count()) await makeDefault.click();
  await expect(original.getByText("Default", { exact: true })).toBeVisible();
});

test("a filesystem becomes the default, then an explicit move enables external editing", async ({ page }) => {
  const clip = await importClip(page, "move-clip.3mf", "Clip to move");
  const detail = page.url();

  await page.goto(settings);
  const storage = page.getByRole("region", { name: "Storage locations" });
  await storage.getByRole("button", { name: "Add location" }).click();
  const add = page.getByRole("dialog", { name: "Connect a storage location" });
  // Fresh local installations have no S3 choice until deployment opts in.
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
  verifyStorageLocation(archiveId);

  await page.goto(detail);
  await expect(page.getByText("Workshop Library", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Move project" }).click();
  const move = page.getByRole("dialog", { name: "Move project?" });
  await move.getByRole("combobox", { name: "To" }).selectOption(archiveId);
  const movePath = `/api/projects/library/${projectIdOf(page)}/move`;
  const [switched] = await Promise.all([
    page.waitForResponse(
      (response) => response.request().method() === "POST" && new URL(response.url()).pathname === movePath,
    ),
    move.getByRole("button", { name: "Move project" }).click(),
  ]);
  expect(switched.status()).toBe(200);
  await expect(move).toBeHidden();
  await expect(page.getByText("Design Archive", { exact: true })).toBeVisible();
  await expect(page).toHaveURL(detail);
  await page.reload();
  await expect(page.locator('img[src$="/cover"]')).toHaveJSProperty("naturalWidth", 1);
  await expectProjectDownloads(page, clip, parts);
  await reviewExternalEdit(page);
});
