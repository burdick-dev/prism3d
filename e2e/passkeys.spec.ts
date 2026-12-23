import { type Browser, expect, type Page, test } from "@playwright/test";
import { assistant, connection } from "./place-sensors";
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

  const { baseURL } = test.info().project.use;
  const context = await browser.newContext(baseURL === undefined ? {} : { baseURL });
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
  await expect(grace.getByRole("heading", { name: "Appearance" })).toBeVisible();
  await expect(assistant(grace)).toHaveCount(0);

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
  const { baseURL } = test.info().project.use;
  const context = await browser.newContext(baseURL === undefined ? {} : { baseURL });
  const page = await context.newPage();
  await holdsPasskeys(page);
  await page.goto("/login");
  return { context, page };
}

test("suspension cuts off the same Member session across Workshop services", async ({ page, browser }) => {
  await signIn(page);
  const invite = await page.request.post("/api/people/invites");
  expect(invite.status()).toBe(201);
  const other = await newDevice(browser);
  await other.page.getByText("Have an invite code?").click();
  await other.page.getByRole("textbox", { name: "Invite code" }).fill((await invite.json()).code);
  await other.page.getByRole("textbox", { name: "Your name" }).fill("Robin");
  await other.page.getByRole("button", { name: "Join with a passkey" }).click();
  await expect(other.page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();

  const member = other.page.request;
  const { profile, version, role } = await (await member.get("/api/session/permissions")).json();
  expect(role).toBe("member");
  const headers = { "X-Prism3D-Role": "admin", "X-Prism3D-Profile": profile };
  const reads = ["/api/printers", "/api/filament/spools", "/api/projects/library", "/api/production/queue"];
  for (const path of reads) {
    const response = await member.get(path, { headers });
    expect(response.status()).toBe(200);
    expect(response.headers()["cache-control"]).toBe("private, no-store");
  }
  const preferences = [
    ["/api/printers/display-preference", { default_view: "cards" }],
    [
      "/api/printers/camera-preferences",
      { live_feeds: "all", max_live_feeds: 2, snapshot_interval_seconds: 10, show_without_camera: true },
    ],
  ] as const;
  for (const [path, defaults] of preferences) {
    const response = await member.get(path);
    expect(response.status()).toBe(200);
    expect(response.headers()["cache-control"]).toBe("no-store");
    expect(await response.json()).toEqual({ ...defaults, profile_scope: profile });
  }
  for (const path of [
    "/api/sign-in-policy",
    "/api/filament/clients",
    "/api/projects/storage/settings",
    connection,
    `${connection}/devices`,
  ]) {
    expect((await member.get(path, { headers })).status()).toBe(403);
  }
  expect((await member.put("/api/filament/place-climate/ABC", { headers, data: {} })).status()).toBe(403);
  const suspend = await page.request.put(`/api/people/${profile}/access`, { data: { role: "suspended", version } });
  expect(suspend.status()).toBe(204);
  for (const path of reads) {
    expect((await member.get(path, { headers })).status()).toBe(401);
  }
  for (const [path] of preferences) {
    expect((await member.get(path)).status()).toBe(401);
  }
  await other.context.close();
});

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
