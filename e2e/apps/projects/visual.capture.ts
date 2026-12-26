import { expect } from "@playwright/test";
import type { Design } from "../../../apps/projects/web/src/designs/model";
import type { FileRevision, ProjectHistory } from "../../../apps/projects/web/src/project-files/file-api";
import type { Project } from "../../../apps/projects/web/src/screen/library";
import { capture, fixedWorkshop } from "../../visual";
import { answerDestinations, answerRead, designsApi, importHeaders, libraryApi, test } from "./fixtures";

fixedWorkshop();

const root = "apps/projects/web/src";
const shared = "shared/web/document.css";
const bracket: Project = {
  id: "bracket",
  title: "Desk bracket",
  kind: "print",
  creator: "Rowan",
  license: "CC BY 4.0",
  source_url: null,
  file_name: "bracket.3mf",
  file_count: 2,
  revision_id: "first",
  location_id: "workshop",
  location_name: "Workshop Library",
  location_revision: "one",
  can_move: true,
  details: { description: "Holds a shelf under a desk.", plate_count: 2 },
};
const hook: Project = {
  ...bracket,
  id: "hook",
  title: "Bench hook",
  kind: "exchange",
  creator: null,
  license: null,
  file_name: "hook.step",
  file_count: 1,
  details: null,
};

test("capture the Library with two saved projects", async ({ page }, info) => {
  await answerRead(page, libraryApi, { storage_configured: true, projects: [bracket, hook] });
  await page.goto("/library");
  const row = page.getByRole("listitem").filter({ has: page.getByRole("link", { name: bracket.title }) });
  await expect(row).toBeVisible();
  const sources = [
    `${root}/elements/library/library.ts`,
    `${root}/elements/library/rows.ts`,
    `${root}/elements/library/library.css`,
    shared,
  ];
  const header = [`${root}/elements/page/page.ts`, `${root}/screen/ui.ts`, `${root}/elements/page/page.css`, shared];
  await capture(page, info, "library", {
    "current-section": {
      locator: page.getByRole("navigation", { name: "Library" }).getByRole("link", { name: "Projects" }),
      sources: header,
    },
    add: { locator: page.getByRole("link", { name: "Add to Library" }), sources },
    search: { locator: page.getByRole("searchbox", { name: "Search projects" }), sources },
    results: { locator: page.getByRole("region", { name: "Saved projects" }), sources },
    "project-row": { locator: row, sources },
    "project-title": { locator: row.getByRole("heading"), sources },
  });
});

test("capture a project with its files, snapshots and working directory", async ({ page }, info) => {
  const revision: FileRevision = {
    id: bracket.revision_id,
    file_name: bracket.file_name,
    origin: "manual_import",
    saved_at: "2026-01-01T13:12:11Z",
    saved_by: "maker",
    parent_revision_id: null,
    derivation: null,
    size: 1600,
    sha256: "a".repeat(64),
  };
  const detail = `${libraryApi}/${bracket.id}`;
  // A hidden move keeps the external-change scan, which would poll, out of the capture.
  await answerRead(page, detail, { ...bracket, can_move: false });
  await answerRead(page, `${detail}/files`, {
    generation: 1,
    models: [{ id: "arm", name: "Arm" }],
    files: [
      { id: "plate", file_name: bracket.file_name, kind: "print", model_id: null, revisions: [revision] },
      {
        id: "arm-source",
        file_name: "arm.step",
        kind: "exchange",
        model_id: "arm",
        revisions: [{ ...revision, id: "arm-first", file_name: "arm.step" }],
      },
    ],
  } satisfies ProjectHistory);
  await answerRead(page, `${detail}/snapshots`, {
    snapshots: [
      {
        id: "fit",
        name: "First fit",
        description: null,
        created_by: "maker",
        created_at: "2026-01-01T14:00:00Z",
        generation: 1,
        release: true,
        file_count: 2,
      },
    ],
  });
  await answerRead(page, `${detail}/working-directory`, {
    location_id: bracket.location_id,
    location_revision: bracket.location_revision,
    directory: "desk-bracket",
    ready: true,
    published: true,
  });
  await page.goto(`/library/${bracket.id}`);
  const files = page.getByRole("navigation", { name: "File browser" });
  const directory = page.getByRole("region", { name: "Working directory" });
  await page.getByRole("button", { name: "Snapshots" }).click();
  const snapshot = page.getByRole("button", { name: "First fit" });
  await expect(files.getByRole("button", { name: /arm\.step/ })).toBeVisible();
  await expect(directory).toBeVisible();
  await expect(snapshot).toBeVisible();
  const element = `${root}/elements/project-detail`;
  const header = [`${element}/project-detail.ts`, `${element}/project-detail.css`, shared];
  const browser = [
    `${element}/browser.ts`,
    `${element}/file-browser.css`,
    `${element}/project-detail.css`,
    "shared/web/chip.css",
    shared,
  ];
  const panels = [`${element}/file-panels.css`, `${element}/project-detail.css`, shared];
  await capture(page, info, "project", {
    title: { locator: page.getByRole("heading", { name: bracket.title }), sources: header },
    about: { locator: page.locator("#about"), sources: header },
    files: { locator: page.locator("#files"), sources: [`${element}/files.ts`, ...header] },
    "file-browser": { locator: files, sources: browser },
    "pinned-filter": { locator: files.getByRole("button", { name: "Pinned", exact: true }), sources: browser },
    "file-search": { locator: files.getByRole("searchbox", { name: "Find files" }), sources: browser },
    "file-entry": { locator: files.getByRole("button", { name: /arm\.step/ }), sources: browser },
    snapshot: { locator: snapshot, sources: [`${element}/snapshots.ts`, ...panels] },
    "working-directory": { locator: directory, sources: [`${element}/publication.ts`, ...panels] },
  });
});

test("capture the ways to add files to the Library", async ({ page }, info) => {
  await page.route(`**${libraryApi}`, (route) =>
    route.fulfill({
      headers: importHeaders,
      json: { storage_configured: true, projects: [bracket], inboxes: ["Incoming"] },
    }),
  );
  await answerDestinations(page);
  await page.goto("/library/import");
  const choose = page.getByRole("button", { name: "Choose files" });
  await expect(choose).toBeVisible();
  const element = `${root}/elements/import-project`;
  const sources = [
    `${element}/import-project.ts`,
    `${element}/import-project.css`,
    `${root}/intake/device-picker.ts`,
    `${root}/intake/inbox-picker.ts`,
    "shared/web/action.css",
    shared,
  ];
  const panel = (label: string) => page.locator("projects-import-project .card").filter({ hasText: label });
  await capture(page, info, "add-to-library", {
    "device-panel": { locator: panel("From this device"), sources },
    "drop-zone": {
      locator: page.locator(".projects-import-project-drop-zone"),
      sources,
    },
    "choose-files": { locator: choose, sources },
    "choose-inbox": { locator: page.getByRole("button", { name: "Choose from Inbox" }), sources },
    "saved-revision": { locator: page.getByRole("button", { name: "From a saved revision" }), sources },
    "details-panel": { locator: panel("Other places to get files"), sources },
  });
});

test("capture My Designs with active and completed work", async ({ page }, info) => {
  const design: Design = {
    id: "shelf",
    status: "active",
    details: {
      title: "Shelf for the dryer",
      notes: "Measure the rail twice",
      source_url: null,
      stage: "design",
      priority: "high",
      printer_type: null,
      material: null,
    },
    target: null,
  };
  const items: Design[] = [
    design,
    { ...design, id: "clip", details: { ...design.details, title: "Cable clip", notes: null, priority: "normal" } },
    { ...design, id: "knob", status: "completed", details: { ...design.details, title: "Vise knob", stage: "ready" } },
  ];
  await answerRead(page, designsApi, { scope: "maker-scope", revision: "queue", items });
  await page.goto("/workspace");
  const card = page.getByRole("article", { name: design.details.title });
  await expect(card).toBeVisible();
  const sources = [
    `${root}/designs/list.ts`,
    `${root}/designs/view.ts`,
    `${root}/elements/my-designs/my-designs.css`,
    shared,
  ];
  await capture(page, info, "my-designs", {
    "current-section": {
      locator: page.getByRole("navigation", { name: "Workspace" }).getByRole("link", { name: "My Designs" }),
      sources,
    },
    add: { locator: page.getByRole("button", { name: "Add a design" }), sources },
    card: { locator: card, sources },
    "card-title": { locator: card.getByRole("heading"), sources },
    resume: { locator: card.getByRole("button", { name: "Resume" }), sources },
    reorder: { locator: card.getByRole("button", { name: "Reorder" }), sources },
    completed: { locator: page.getByRole("article", { name: "Vise knob" }), sources },
  });
});
