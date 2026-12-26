import type { FileRevision, ProjectHistory } from "../../../apps/projects/web/src/project-files/file-api";
import type { Project } from "../../../apps/projects/web/src/screen/library";
import { verifyBudget } from "../figma/check";
import { checkControls } from "../figma/controls";
import { answerRead, importHeaders, libraryApi, test } from "./fixtures";

const project: Project = {
  id: "bracket",
  title: "Desk bracket",
  kind: "print",
  creator: null,
  license: null,
  source_url: null,
  file_name: "bracket.3mf",
  file_count: 1,
  revision_id: "first",
  location_id: "workshop",
  location_name: "Workshop Library",
  location_revision: "one",
  can_move: true,
  details: { has_cover: true },
};

test("Add to Library actions match the Figma components", async ({ page }) => {
  await page.route(`**${libraryApi}`, (route) =>
    route.fulfill({
      headers: importHeaders,
      json: { storage_configured: true, projects: [project], inboxes: ["Incoming"] },
    }),
  );
  await page.goto("/library/import");

  // The three intake choices use Projects' own button, secondary and link styles, all on native buttons.
  await checkControls(page, "projects-import-project", {
    primary: page.getByRole("button", { name: "Choose files" }),
    secondary: page.getByRole("button", { name: "Choose from Inbox" }),
    text: page.getByRole("button", { name: "From a saved revision" }),
  });
});

test("Project file filters, snapshot controls and file type match the Figma components", async ({ page }) => {
  const revision: FileRevision = {
    id: project.revision_id,
    file_name: project.file_name,
    origin: "manual_import",
    saved_at: "2026-04-03T13:12:11Z",
    saved_by: "maker",
    parent_revision_id: null,
    derivation: null,
    size: 1600,
    sha256: "a".repeat(64),
  };
  const detail = `${libraryApi}/${project.id}`;
  await answerRead(page, detail, project);
  await answerRead(page, `${detail}/files`, {
    generation: 1,
    models: [],
    files: [{ id: "plate", file_name: project.file_name, kind: "print", model_id: null, revisions: [revision] }],
  } satisfies ProjectHistory);
  await answerRead(page, `${detail}/snapshots`, { snapshots: [] });
  await page.route(`**${detail}/working-directory`, (route) => route.fulfill({ status: 404 }));
  // Without a cover, the placeholder repeats the badge's 3MF label.
  await page.route(`**${detail}/cover`, (route) =>
    route.fulfill({ contentType: "image/svg+xml", body: '<svg xmlns="http://www.w3.org/2000/svg"/>' }),
  );
  await page.goto(`/library/${project.id}`);
  await checkControls(page, "projects-project-detail:jumps", {
    chip: [page.getByRole("link", { name: "Browse files" })],
  });
  await page.getByRole("button", { name: "Snapshots" }).click();
  const filters = page.getByRole("navigation", { name: "File browser" });
  await filters.getByRole("button", { name: "Pinned" }).click();

  // The snapshot checkbox inherits the shared form styles beside a restyled input and pressed filters.
  await checkControls(page, "projects-project-detail", {
    field: page.getByRole("textbox", { name: "Snapshot name" }),
    checkbox: page.getByRole("checkbox", { name: "Mark as release" }),
    chip: [
      filters.getByRole("button", { name: "Branched", pressed: false }),
      filters.getByRole("button", { name: "Pinned", pressed: true }),
    ],
    badge: page.getByText("3MF", { exact: true }),
  });
});

test("Projects agrees with the Figma difference budget", verifyBudget);
