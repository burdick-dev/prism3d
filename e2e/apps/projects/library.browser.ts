import { expect } from "@playwright/test";
import type { Project } from "../../../apps/projects/web/src/screen/library";
import { answerRead, libraryApi, test } from "./fixtures";

const record: Project = {
  id: "bench-clamp",
  title: "Bench clamp",
  source_url: null,
  kind: "exchange",
  creator: null,
  license: null,
  file_name: "clamp.step",
  original: { file_name: "clamp.step", size: 64, sha256: "a".repeat(64) },
  revision_id: "first-save",
  location_id: "workshop",
  location_name: "Workshop Library",
  location_revision: "one",
  can_move: false,
};
const detail = `${libraryApi}/bench-clamp`;

test("Library offers the exact original revision of a local STEP rather than a rebuilt 3MF", async ({ page }) => {
  await answerRead(page, libraryApi, { storage_configured: true, projects: [record] });
  await answerRead(page, detail, record);
  await page.route(`**${detail}/working-directory`, (route) => route.fulfill({ status: 404 }));
  await page.goto("/library");
  await page.getByRole("searchbox", { name: "Search projects" }).fill("bench");
  await page.getByRole("link", { name: "Bench clamp", exact: true }).click();
  await expect(page).toHaveURL("/library/bench-clamp");
  const link = page.getByRole("link", { name: "Download original", exact: true });
  await expect(link).toHaveAttribute("href", "/api/projects/library/bench-clamp/revisions/first-save/original");
  await expect(link).toHaveAttribute("download", "");
  await expect(page.getByRole("link", { name: "Download 3MF" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: /^View on / })).toHaveCount(0);
});

test("Library can filter by a credited license URL without visiting the terms", async ({ page }) => {
  const terms = "https://licenses.example.test/clamp-terms";
  const licensed = { ...record, license: terms };
  await answerRead(page, libraryApi, { storage_configured: true, projects: [licensed] });
  await answerRead(page, detail, licensed);
  await page.route(`**${detail}/working-directory`, (route) => route.fulfill({ status: 404 }));

  await page.goto("/library");
  const card = page.getByRole("listitem").getByRole("link", { name: "Bench clamp", exact: true });
  const search = page.getByRole("searchbox", { name: "Search projects" });
  await expect(card).toHaveAttribute("href", "/library/bench-clamp");
  await search.fill("different-terms");
  await expect(card).toHaveCount(0);
  await search.fill("clamp-terms");
  await expect(card).toHaveAttribute("href", "/library/bench-clamp");
  await card.click();
  await expect(page.getByRole("definition")).toHaveText(terms);
  await page.goBack();
  await expect(card).toBeFocused();
  await expect(search).toHaveValue("clamp-terms");
  // The fixture rejects any request outside Projects, including a request for the license terms.
});
