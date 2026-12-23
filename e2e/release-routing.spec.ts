import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

test("the packaged Production queue is read-only and requires a Workshop session", async ({ page, request }) => {
  const path = "/api/production/queue";
  const unsigned = await request.get(path, { headers: { "X-Prism3D-Role": "admin" } });
  expect(unsigned.status()).toBe(401);

  await signIn(page);
  const queue = await page.request.get(path);
  expect(queue.status()).toBe(200);
  expect(queue.headers()["cache-control"]).toBe("private, no-store");
  expect(await queue.json()).toEqual([]);
  expect((await page.request.post(path)).status()).toBe(405);
  expect((await page.request.post("/api/production/start")).status()).toBe(404);
});

test("the Host answers admitted Filament documents while keeping the app asset boundary", async ({ page }) => {
  await signIn(page);
  const pageResponse = await page.goto("/filament/catalog");
  expect(pageResponse?.status()).toBe(200);
  expect(pageResponse?.headers()["x-prism3d-document"]).toBe("host");
  await expect(page.getByRole("searchbox", { name: "Search the catalog" })).toBeVisible();
  const missing = await page.request.get("/filament/assets/missing-release-file.js");
  expect(missing.status()).toBe(404);
  expect(missing.headers()["x-prism3d-document"]).toBeUndefined();
});

test("the Projects gate controls the Host's document, not the public fallback route", async ({ page, request }) => {
  const signedOut = await request.get("/projects/discover?from=bookmark", { maxRedirects: 0 });
  expect(signedOut.status()).toBe(302);
  expect(signedOut.headers()["location"]).toBe("/login/return/projects/discover?from=bookmark");

  await signIn(page);
  const pageResponse = await page.goto("/projects/discover?from=bookmark");
  expect(pageResponse?.status()).toBe(200);
  expect(pageResponse?.headers()["x-prism3d-document"]).toBe("host");
  await expect(page.getByRole("link", { name: "Library", exact: true }).first()).toBeVisible();
  for (const [path, owner] of [
    ["/library/not-a-project-id", "projects"],
    ["/projects/assets/missing.js", undefined],
    ["/_prism3d/release/projects", undefined],
  ] as const) {
    const response = await page.request.get(path);
    expect(response.status()).toBe(404);
    expect(response.headers()["x-prism3d-document"]).toBe(owner);
  }
});

test("the frame, Settings and owner sections load the same Lit runtime", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings?category=projects");
  await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();
  const copies = await page.evaluate(() =>
    ["litHtmlVersions", "litElementVersions", "reactiveElementVersions"].map((name) => {
      const versions: unknown = Reflect.get(window, name);
      return Array.isArray(versions) ? versions.length : 0;
    }),
  );
  expect(copies).toEqual([1, 1, 1]);
});
