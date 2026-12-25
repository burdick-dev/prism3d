import { expect } from "@playwright/test";
import { test } from "../owner-session";
import { clipFile, listing } from "../projects-owner-files";
import { benchmark, clickToRender } from "./interaction";

test("Projects: save 3MF to Library detail", async ({ page }, info) => {
  const clip = clipFile("benchmark.3mf");
  await benchmark(info, info.title, async (round) => {
    const title = `Cable clip ${round}`;
    await page.goto("/projects/library/import?source=listing");
    await page.getByLabel("3MF file", { exact: true }).setInputFiles(clip);
    await page.getByLabel("Project name", { exact: true }).fill(title);
    await page.getByLabel("Original listing URL", { exact: true }).fill(listing);
    const [saved, sample] = await Promise.all([
      page.waitForResponse(
        (response) =>
          response.request().method() === "POST" && new URL(response.url()).pathname === "/api/projects/library",
      ),
      clickToRender(page.getByRole("button", { name: "Save project", exact: true }), {
        selector: "main h2",
        text: title,
      }),
    ]);
    expect(saved.status()).toBe(201);
    await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
    await expect(page.getByText(/Revision 1/)).toBeVisible();
    return sample;
  });
});
