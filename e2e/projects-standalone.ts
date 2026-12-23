import { expect, type Page, test } from "@playwright/test";
import { releaseManifest } from "./release-document";

const library = "/library";
const workspace = "/workspace";
const settings = "/settings?category=projects";

async function setup(page: Page, code: string) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2",
      transport: "internal",
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });
  await page.getByRole("textbox", { name: "Your name" }).fill("Ada");
  await page.getByRole("button", { name: "Set up with a passkey" }).evaluate((button: HTMLButtonElement, value) => {
    const field = button.form?.elements.namedItem("code");
    if (!(field instanceof HTMLInputElement)) throw new Error("Missing enrollment code");
    field.value = value;
    try {
      button.click();
    } finally {
      field.value = "";
    }
  }, code);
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
  await setup(page, code);
  await expect(page).toHaveURL(`${library}?from=saved-link`);
  await expect(page.getByRole("heading", { name: "Library", exact: true })).toBeVisible();

  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav.getByRole("link", { name: "Library", exact: true })).toBeVisible();
  await expect(nav.getByRole("link")).toHaveCount(2);
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["projects", "settings"]);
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
  await expect(sections.getByRole("link")).toHaveCount(2);
  await expect(sections.getByRole("link", { name: "Library" })).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();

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
