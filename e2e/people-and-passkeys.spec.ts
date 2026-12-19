import { type Browser, expect, type Locator, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

// All scenarios that create invites share one workshop roster. Keep them in this file
// so Playwright doesn't create another invite while the withdrawal test counts them.
test("the person who set the workshop up invites someone, then withdraws the invite", async ({ page }) => {
  await signIn(page);
  // In a short window, inserting the invite and its code can put the result below the fold.
  await page.setViewportSize({ width: 1280, height: 200 });
  await page.goto("/settings");
  const people = page.locator("section.people");
  const me = people.getByRole("article").filter({ hasText: "· You" });
  await expect(me).toContainText("Ada");
  await expect(me).toContainText("Signs in with Sandbox");

  const create = people.getByRole("button", { name: "Create invite code" });
  await create.click();
  const shown = people.getByRole("status");
  const code = shown.locator("code");
  await expect
    .poll(() => code.evaluate((el) => /^[A-Z2-9]{4}-[A-Z2-9]{4}-[A-Z2-9]{4}$/.test(el.textContent ?? "")))
    .toBe(true);
  const open = people.getByRole("article").filter({ hasText: "Invite code" });
  await expect(open).toHaveCount(1);
  await expect(create).toBeEnabled();
  await expect.poll(() => viewportRatio(code)).toBe(1);
  await expect(create).toBeFocused();

  await open.getByRole("button", { name: "Withdraw" }).click();
  await expect(open).toHaveCount(0);
  await expect(shown).toHaveCount(0);
});

// Report geometry, not the code that Playwright's element diagnostics would print.
function viewportRatio(code: Locator): Promise<number> {
  return code.evaluate(
    (el) =>
      new Promise((resolve) => {
        const observer = new IntersectionObserver(([entry]) => {
          observer.disconnect();
          resolve(entry?.intersectionRatio ?? 0);
        });
        observer.observe(el);
      }),
  );
}

test("an account the workshop does not know is asked for an invite code", async ({ page }) => {
  await page.goto("/login?error=unknown");
  await expect(page.getByRole("alert")).toContainText("not part of this workshop");
  const code = page.getByRole("textbox", { name: "Invite code" });
  await expect(code).toBeVisible();
  await expect(page.getByRole("button", { name: "Join with Sandbox" })).toBeVisible();
});

/** Gives the browser a place to keep passkeys, as a phone or password manager would, that says yes at once. */
async function holdsPasskeys(page: Page) {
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
}

test("someone invited joins with a passkey, then signs in with it again", async ({ page, browser }) => {
  await signIn(page);
  await page.goto("/settings");
  const people = page.locator("section.people");
  await people.getByRole("button", { name: "Create invite code" }).click();
  const code = (await people.getByRole("status").locator("code").textContent()) ?? "";

  const context = await browser.newContext({ baseURL: test.info().project.use.baseURL });
  const grace = await context.newPage();
  await holdsPasskeys(grace);
  await grace.goto("/login");
  await grace.getByText("Have an invite code?").click();
  await grace.getByRole("textbox", { name: "Invite code" }).fill(code);
  await grace.getByRole("textbox", { name: "Your name" }).fill("Grace");
  await grace.getByRole("button", { name: "Join with a passkey" }).click();
  await expect(grace.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();

  // Signed out, the passkey signs back in and goes on to the page asked for. The workshop is left
  // first: open, it would notice the session gone and send the page to sign-in on its own.
  await grace.goto("about:blank");
  await context.clearCookies();
  await grace.goto("/login?next=/settings");
  await grace.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(grace).toHaveURL("/settings");

  // The bundled Projects service accepts the same Prism3D passkey session, without a second login.
  const projects = await grace.request.get("/api/projects/health", {
    headers: { "X-Prism3D-Profile": "not-a-profile" },
    maxRedirects: 0,
  });
  expect(projects.status()).toBe(200);
  expect(await projects.text()).toBe("ok");

  // A return address off this site is never followed: sign-in lands on the workshop instead.
  await grace.goto("about:blank");
  await context.clearCookies();
  await grace.goto("/login?next=//example.com/");
  await grace.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(grace.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  expect(new URL(grace.url()).host).toBe(new URL(test.info().project.use.baseURL ?? "").host);
  await context.close();
});

/** A second browser, with its own place to keep passkeys, on the workshop's sign-in page. */
async function newDevice(browser: Browser) {
  const context = await browser.newContext({ baseURL: test.info().project.use.baseURL });
  const page = await context.newPage();
  await holdsPasskeys(page);
  await page.goto("/login");
  return { context, page };
}

test("a My Designs draft cannot be saved under a different signed-in profile", async ({ page, browser }) => {
  await signIn(page);
  await page.goto("/settings");
  const people = page.locator("section.people");
  await people.getByRole("button", { name: "Create invite code" }).click();
  const invite = (await people.getByRole("status").locator("code").textContent()) ?? "";
  const other = await newDevice(browser);
  await other.page.getByText("Have an invite code?").click();
  await other.page.getByRole("textbox", { name: "Invite code" }).fill(invite);
  await other.page.getByRole("textbox", { name: "Your name" }).fill("Sam");
  await other.page.getByRole("button", { name: "Join with a passkey" }).click();
  await expect(other.page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();

  await page.goto("/projects/workspace");
  await page.getByRole("button", { name: "Add a design" }).click();
  await page.getByRole("button", { name: "Write an idea" }).click();
  await page.getByLabel("Title", { exact: true }).fill("Ada’s private draft");
  // Another tab changed the session while this form was already open.
  await page.context().clearCookies();
  await page.context().addCookies(await other.context.cookies());
  const save = page.waitForResponse(
    (response) => response.url().endsWith("/api/projects/designs") && response.request().method() === "POST",
  );
  await page.getByRole("button", { name: "Save idea" }).click();
  expect((await save).status()).toBe(412);
  await expect(page.getByRole("heading", { name: "What would you like to make?" })).toBeVisible();
  await other.page.goto("/projects/workspace");
  await expect(other.page.getByRole("heading", { name: "What would you like to make?" })).toBeVisible();
  await other.context.close();
});

test("a code from Add a device puts a second passkey on the profile, and a lost one is removed", async ({
  page,
  browser,
}) => {
  await signIn(page);
  await page.goto("/settings");
  await page.locator("section.people").getByRole("button", { name: "Create invite code" }).click();
  const invite = (await page.locator("section.people").getByRole("status").locator("code").textContent()) ?? "";

  const first = await newDevice(browser);
  await first.page.getByText("Have an invite code?").click();
  await first.page.getByRole("textbox", { name: "Invite code" }).fill(invite);
  await first.page.getByRole("textbox", { name: "Your name" }).fill("Hedy");
  await first.page.getByRole("button", { name: "Join with a passkey" }).click();
  await expect(first.page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  await first.page.goto("/settings");
  await first.page.getByRole("button", { name: "Add a device" }).click();
  const code = (await first.page.locator("section.people").getByRole("status").locator("code").textContent()) ?? "";

  const second = await newDevice(browser);
  await second.page.getByText("Adding a device?").click();
  await second.page.getByRole("textbox", { name: "Device or recovery code" }).fill(code);
  await second.page.getByRole("button", { name: "Add a passkey" }).click();
  await expect(second.page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();

  // The new device signs in as Hedy, who now has two passkeys; it removes the first as lost.
  await second.page.goto("/settings");
  const keys = second.page.getByRole("list", { name: "Hedy's passkeys" }).getByRole("listitem");
  await expect(keys).toHaveCount(2);
  await keys.first().getByRole("button", { name: "Remove" }).click();
  await second.page.getByRole("alertdialog").getByRole("button", { name: "Remove" }).click();
  await expect(keys).toHaveCount(1);
  await expect(keys.first().getByRole("button", { name: "Remove" })).toHaveCount(0);

  // The first device was signed in with the passkey removed, so its session is over.
  await first.page.goto("/settings");
  await expect(first.page).toHaveURL(/\/login/);
  await first.context.close();
  await second.context.close();
});
