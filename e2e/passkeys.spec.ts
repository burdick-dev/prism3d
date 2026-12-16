import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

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
  await expect(grace).toHaveURL(/\/settings$/);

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
