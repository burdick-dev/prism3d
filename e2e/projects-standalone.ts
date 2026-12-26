import { expect, type Page, test } from "@playwright/test";
import { enroll } from "./owner-passkey";
import { expectDefaultLocalLibrary } from "./projects-release-storage";
import { releaseManifest } from "./release-document";

const library = "/library";
const workspace = "/workspace";
const settings = "/settings?category=projects";

async function openUploadHelp(page: Page) {
  const help = page.getByRole("link", { name: "Help", exact: true });
  await help.click();
  await expect(page).toHaveURL("/help");
  await expect(page.getByRole("heading", { name: "Help", level: 1 })).toBeVisible();
  await expect(page.getByRole("main").getByRole("region")).toHaveCount(3);
  await expect(help).toHaveAttribute("aria-current", "page");
  const topics = page.getByRole("region", { name: "Library" }).getByRole("listitem");
  await topics.locator('a[href="/help/projects/import"]').click();
  await page.getByRole("article").locator('a[href="/help/projects/print-uploads"]').click();
  await expect(page).toHaveURL("/help/projects/print-uploads");
  await expect(page.getByRole("article")).toBeVisible();
}

async function checkStorageHelp(page: Page) {
  const storage = page.getByRole("region", { name: "Storage locations" });
  const more = storage.getByRole("button", { name: "Learn more" });
  await more.press("Enter");
  const panel = page.getByRole("dialog", { name: "Help" });
  await expect(panel.getByRole("article")).toBeVisible();
  await expect(panel.getByRole("link", { name: "Open in Help" })).toHaveAttribute(
    "href",
    "/help/projects/storage-locations",
  );
  await panel.getByRole("button", { name: "Close help" }).click();
  await expect(more).toBeFocused();
}

test("standalone Projects uses verified identity, the release frame and its own Settings sections", async ({
  page,
}) => {
  const code = process.env["PROJECTS_SETUP_CODE"];
  if (!code) throw new Error("Use the disposable Projects host fixture with its setup code.");
  const forged = { "X-Prism3D-Role": "admin", "X-Prism3D-Profile": "72224391-68ec-417c-9dd4-c94f3e47e646" };
  const forbidden = await page.request.get("/api/projects/library", { headers: forged });
  expect(forbidden.status()).toBe(401);

  await page.goto(`${library}?from=saved-link`);
  expect(new URL(page.url()).searchParams.get("next")).toBe(`${library}?from=saved-link`);
  await enroll(page, "Set up", "Ada", code);
  await expect(page).toHaveURL(`${library}?from=saved-link`);
  await expect(page.getByRole("heading", { name: "Library", exact: true })).toBeVisible();
  await expectDefaultLocalLibrary(page);

  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav.getByRole("link", { name: "Library", exact: true })).toBeVisible();
  await expect(nav.getByRole("link")).toHaveCount(2);
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["projects", "help", "settings"]);
  expect((await page.request.get("/production", { maxRedirects: 0 })).status()).toBe(404);
  await openUploadHelp(page);
  await nav.getByRole("link", { name: "Workspace", exact: true }).click();
  await expect(page).toHaveURL(workspace);
  await expect(page.getByRole("link", { name: "My Designs", exact: true })).toBeVisible();

  await page.goto("/projects/workspace/uploads?from=bookmark");
  await expect(page.getByRole("heading", { name: "Your print uploads" })).toBeVisible();
  await expect(nav.getByRole("link", { name: "Workspace" })).toHaveAttribute("aria-current", "page");
  await page.goto("/projects/library?from=bookmark");
  await expect(
    page.getByRole("navigation", { name: "Library", exact: true }).getByRole("link", { name: "Projects" }),
  ).toHaveAttribute("aria-current", "page");
  await expect(nav.getByRole("link", { name: "Library" })).toHaveAttribute("aria-current", "page");

  await page.goto(settings);
  const sections = page.getByRole("navigation", { name: "Settings categories" });
  await expect(sections.getByRole("link")).toHaveText(["General", "Library", "Storage"]);
  await expect(sections.getByRole("link", { name: "Library" })).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();
  await checkStorageHelp(page);

  const policy = page.getByRole("button", { name: "Revision policies", exact: true });
  await policy.click();
  const editor = page.getByRole("form", { name: "Revision policies" });
  await expect(editor.getByRole("combobox", { name: "Policy scope" })).toHaveValue("");
  const capture = editor.getByRole("combobox", { name: "Capture" });
  await expect(capture).toHaveValue("manual");
  await capture.selectOption("every");
  const saved = page.waitForResponse(
    (response) =>
      new URL(response.url()).pathname === "/api/projects/revision-policies" && response.request().method() === "PUT",
  );
  await editor.getByRole("button", { name: "Save policy" }).click();
  expect((await saved).status()).toBe(200);
  await page.reload();
  await policy.click();
  await expect(capture).toHaveValue("every");
  expect((await page.request.get("/projects/assets/absent.js")).status()).toBe(404);
});

test("the packaged Projects document keeps its routes and access checks beneath a Supervisor prefix", async ({
  page,
}) => {
  // #500 owns the production package. Supply the same trusted document metadata and
  // permission responses as an ingress host, but use the candidate's real release assets.
  const prefix = "/api/hassio_ingress/projects-fixture";
  const supplied = await page.request.get("/login");
  expect(supplied.ok()).toBe(true);
  const document = (await supplied.text())
    .replace('<html lang="en"', `<html lang="en" data-filament-host="home-assistant" data-ingress-path="${prefix}"`)
    .replaceAll("/projects/assets/", `${prefix}/projects/assets/`);
  let denied = false;
  const addresses: string[] = [];
  await page.route(`${prefix}/**`, async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname.slice(prefix.length);
    if (path.startsWith("/projects/assets/")) {
      await route.fulfill({ response: await route.fetch({ url: `${url.origin}${path}` }) });
    } else if (path === "/api/session/permissions") {
      await route.fulfill({ json: { role: "member", profile: "ingress-fixture", version: 1, printer_ids: null } });
    } else if (path === "/api/projects/library") {
      expect(route.request().headers()["x-filament-if-profile"]).toBe("ingress-fixture");
      await route.fulfill(denied ? { status: 401 } : { json: { projects: [], storage_configured: true } });
    } else if (path === "/library") {
      await route.fulfill({ contentType: "text/html; charset=utf-8", body: document });
    } else {
      await route.fulfill({ status: 404 });
    }
  });
  page.on("request", (request) => addresses.push(new URL(request.url()).pathname));
  await page.goto(`${prefix}/library`);
  await expect(page.getByRole("heading", { name: "No saved projects yet" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Add to Library" })).toHaveAttribute("href", `${prefix}/library/import`);
  denied = true;
  await page.reload();
  await expect(page.getByRole("alert")).toContainText("Could not verify workshop access.");
  await expect(page.getByRole("link", { name: "Sign in" })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "No saved projects yet" })).toHaveCount(0);
  await expect(page).toHaveURL(`${prefix}/library`);
  expect(addresses).toContain(`${prefix}/api/projects/library`);
  expect(addresses.filter((path) => path.startsWith("/api/") && !path.startsWith(`${prefix}/`))).toEqual([]);
});
