import { expect, test } from "@playwright/test";
import { publishedUrl } from "./release-document";
import { signIn } from "./sign-in";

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

test("the workflow-enabled Workshop mounts the same Production publication from its release document", async ({
  page,
  request,
}) => {
  const signedOut = await request.get("/production?from=bookmark", { maxRedirects: 0 });
  expect(signedOut.status()).toBe(303);
  expect(new URL(signedOut.headers()["location"] ?? "", signedOut.url()).searchParams.get("next")).toBe(
    "/production?from=bookmark",
  );
  await signIn(page);
  const nav = page.getByRole("navigation", { name: "Main" });
  const destination = nav.getByRole("link", { name: "Production", exact: true });
  const url = await publishedUrl(page, "@prism3d/production/page");
  expect(url).toBe("/assets/apps/production/elements/production-page.js");
  const api: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (pathname.startsWith("/api/") && !pathname.startsWith("/api/session/")) api.push(pathname);
  });
  const load = page.waitForResponse((response) => new URL(response.url()).pathname === url);
  await destination.click();
  expect((await load).ok()).toBe(true);
  const production = page.locator("production-page");
  await expect(production.getByRole("heading", { name: "Production", exact: true })).toBeVisible();
  await expect(production.getByRole("heading", { name: "Production is on its way" })).toBeVisible();
  await expect(production.locator("button, a, input")).toHaveCount(0);
  await expect(destination).toHaveAttribute("aria-current", "page");
  expect(api).toEqual([]);

  await nav.getByRole("link", { name: "Workspace" }).click();
  await expect(page).toHaveURL("/workspace");
  await expect(page.getByRole("link", { name: "My Designs" })).toBeVisible();
  await expect(destination).toHaveAttribute("href", "/production");

  await page.route(url, (route) => route.fulfill({ status: 503 }));
  expect((await page.goto("/production?from=bookmark"))?.status()).toBe(200);
  await expect(page.getByRole("main").getByRole("alert")).toBeVisible();
  await expect(production).toHaveCount(0);
  await expect(destination).toHaveAttribute("aria-current", "page");
  await page.unroute(url);
  await page.reload();
  await expect(production.getByRole("heading", { name: "Production is on its way" })).toBeVisible();
});
