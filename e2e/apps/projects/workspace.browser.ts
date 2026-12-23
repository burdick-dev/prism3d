import { expect, type Page } from "@playwright/test";
import type { Design } from "../../../apps/projects/web/src/designs/model";
import type { FileRevision, ProjectHistory } from "../../../apps/projects/web/src/project-files/file-api";
import type { Project } from "../../../apps/projects/web/src/screen/library";
import { answerRead, designsApi, libraryApi, test } from "./fixtures";

const project: Project = {
  id: "bench-hook",
  title: "Bench hook",
  source_url: null,
  kind: "exchange",
  creator: null,
  license: null,
  file_name: "hook.step",
  file_count: 1,
  revision_id: "first-fit",
  location_id: "workshop",
  location_name: "Workshop Library",
  location_revision: "original-location",
  can_move: false,
};
const api = `${libraryApi}/bench-hook`;
const original: FileRevision = {
  id: "first-fit",
  parent_revision_id: null,
  derivation: null,
  file_name: "hook.step",
  size: 2000,
  sha256: "a".repeat(64),
  saved_at: "2026-04-03T13:12:11Z",
  saved_by: "maker",
  origin: "local_upload",
};
const history: ProjectHistory = {
  generation: 2,
  models: [{ id: "hook", name: "Hook" }],
  files: [
    {
      id: "hook-source",
      model_id: "hook",
      kind: "exchange",
      file_name: "new-hook.step",
      revisions: [
        original,
        { ...original, id: "later-fit", parent_revision_id: "first-fit", file_name: "new-hook.step", origin: "parent" },
      ],
    },
  ],
};
const design: Design = {
  id: "hook-reference",
  status: "active",
  details: {
    title: "Check first fit",
    notes: "Measure the rail twice",
    source_url: null,
    stage: "idea",
    priority: "normal",
    printer_type: null,
    material: null,
  },
  target: { project_id: "bench-hook", revision_id: "first-fit" },
};

async function serveRevision(page: Page) {
  await answerRead(page, designsApi, { scope: "maker-scope", revision: "reference-saved", items: [design] });
  await answerRead(page, api, project);
  await answerRead(page, `${api}/files`, history);
  await page.route(`**${api}/working-directory`, (route) => route.fulfill({ status: 404 }));
}

function resume(page: Page) {
  return page.getByRole("article", { name: "Check first fit" }).getByRole("button", { name: "Resume" });
}

test("Workspace opens the exact saved revision and Back restores focus to the handoff link", async ({ page }) => {
  await serveRevision(page);
  await page.goto("/workspace");
  await resume(page).click();
  const open = page.getByRole("link", { name: "Open project" });
  await expect(open).toHaveAttribute("href", "/library/bench-hook#revision-first-fit");
  await open.click();
  await expect(page.getByRole("group", { name: "hook.step, revision 1", exact: true })).toBeFocused();
  await page.goBack();
  await expect(open).toBeFocused();
});

test("a later Workspace visit with revoked Library access keeps the private note without revealing the project", async ({
  page,
}) => {
  await serveRevision(page);
  await page.goto("/workspace");
  await resume(page).click();
  await expect(page.getByRole("link", { name: "Open project" })).toBeVisible();
  await page.getByRole("button", { name: "Back to My Designs" }).click();
  await page.route(`**${api}`, (route) => route.fulfill({ status: 404 }));
  await resume(page).click();
  await expect(page.getByRole("heading", { name: "Reference unavailable" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Open project" })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Bench hook" })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Selection" })).toHaveCount(0);
  await page.getByRole("button", { name: "Edit details" }).click();
  await expect(page.getByLabel("Private note")).toHaveValue("Measure the rail twice");
});
