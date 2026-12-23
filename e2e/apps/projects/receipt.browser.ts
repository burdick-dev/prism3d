import { expect, type Page } from "@playwright/test";
import type { Project } from "../../../apps/projects/web/src/screen/library";
import { answerDestinations, answerRead, importScope, libraryApi, test, uploadForm } from "./fixtures";

const file = {
  name: "lost.step",
  mimeType: "application/octet-stream",
  buffer: Buffer.from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"),
};
const project: Project = {
  id: "recovered-clamp",
  title: "Recovered clamp",
  kind: "exchange",
  creator: null,
  license: null,
  source_url: null,
  file_name: "lost.step",
  original: { file_name: "lost.step", size: file.buffer.length, sha256: "a".repeat(64) },
  revision_id: "saved-revision",
  location_id: "workshop",
  location_name: "Workshop Library",
  location_revision: "one",
  can_move: false,
};

function sentIds(form: FormData) {
  const plan = form.get("plan");
  if (typeof plan !== "string") throw new Error("Expected a group plan");
  const json: unknown = JSON.parse(plan);
  if (!json || typeof json !== "object" || !("import_id" in json) || typeof json.import_id !== "string") {
    throw new Error("Expected a group import ID");
  }
  const destination = "destination" in json ? json.destination : null;
  if (!destination || typeof destination !== "object" || !("initial_entry_id" in destination)) {
    throw new Error("Expected a new-project plan");
  }
  const id = destination.initial_entry_id;
  if (typeof id !== "string" || !id) throw new Error("Expected an initial entry ID");
  expect(destination).toEqual({ type: "new", initial_entry_id: id, title: "Recovered clamp" });
  return { importId: json.import_id, id };
}

async function serveLostResponse(page: Page) {
  await answerDestinations(page);
  await answerRead(page, `${libraryApi}/recovered-clamp`, project);
  await page.route(`**${libraryApi}/recovered-clamp/working-directory`, (route) => route.fulfill({ status: 404 }));
  let receipt: { importId: string; id: string } | undefined;
  await page.route(`**${libraryApi}/grouped`, async (route) => {
    if (receipt || route.request().method() !== "POST") return route.fallback();
    const form = await uploadForm(route.request());
    const ids = sentIds(form);
    const part = form.get(ids.id);
    if (!part || typeof part === "string") throw new Error("Expected the initial file bytes");
    expect(part.name).toBe("lost.step");
    expect(Buffer.from(await part.arrayBuffer())).toEqual(file.buffer);
    receipt = ids;
    await route.abort("connectionreset");
  });
  await page.route(`**${libraryApi}/receipts/*`, (route) => {
    const path = new URL(route.request().url()).pathname;
    if (
      !receipt ||
      path !== `${libraryApi}/receipts/${receipt.importId}` ||
      route.request().headers()["x-prism3d-import-scope"] !== importScope
    ) {
      return route.fallback();
    }
    return route.fulfill({
      json: {
        project_id: "recovered-clamp",
        entries: [{ id: receipt.id, file_id: "first-file", revision_id: "saved-revision", model_id: "clamp" }],
      },
    });
  });
}

test("after losing the grouped upload response, the browser opens the stored receipt without sending the file again", async ({
  page,
}) => {
  await serveLostResponse(page);
  await page.goto("/library/import");
  await page.getByLabel("Choose files", { exact: true }).setInputFiles(file);
  await page.getByLabel("Project name", { exact: true }).fill("Recovered clamp");
  await page.getByRole("button", { name: "Save to Library" }).click();
  await expect(page).toHaveURL("/library/recovered-clamp");
  await expect(page.getByRole("heading", { name: "Recovered clamp", exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Download original", exact: true })).toHaveAttribute(
    "href",
    "/api/projects/library/recovered-clamp/revisions/saved-revision/original",
  );
});
