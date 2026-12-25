import { type APIRequestContext, expect, type Page, test } from "@playwright/test";
import { guestDrying, manualDrying } from "./assisted-drying";
import { onlyAppOrigin } from "./help-network";
import { monitorDryer, replaceSource, withDryer } from "./place-sensors";
import { remainingWeight } from "./spool-reading";
import { deniedAi, emptyAi, invoiceFlow } from "./standalone-ai";
import { adminSettings, guestNavigation, memberSettings, watchAbsentServices } from "./standalone-shell";

const permissions = "/api/session/permissions";
const policy = "/api/sign-in-policy";
const spools = "/api/filament/spools";
const clients = "/api/filament/clients";

test("a Filament Guest can read account help and only absent apps link out", async ({ page }) => {
  await page.goto("/filament");
  const check = await onlyAppOrigin(page);
  await page.goto("/help/settings/connected-accounts");
  const article = page.getByRole("article");
  await expect(article.locator('a[target="_blank"]')).toHaveCount(3);
  await expect(article.locator('a[data-help="printers.connect"]')).toHaveAttribute(
    "href",
    "https://prism3d.app/docs/printers/connect/#use-prusa-connect",
  );
  await expect(article.locator('a[data-help="projects.find-project"]')).toHaveAttribute(
    "href",
    "https://prism3d.app/docs/projects/find-project/",
  );
  await expect(article.locator('a[data-help="projects.model-communities"]')).toHaveAttribute(
    "href",
    "https://prism3d.app/docs/projects/model-communities/#verify-myminifactory",
  );
  await article.locator('a[data-help="help.workshop"]').click();
  await expect(page).toHaveURL("/help/help/workshop#find-a-missing-destination");
  check();
});

async function passkeys(page: Page) {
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

// Keep one-time codes out of fill() diagnostics and failed-test page snapshots.
async function enroll(page: Page, action: "Set up" | "Join", name: string, code: string) {
  await page.getByRole("textbox", { name: "Your name" }).fill(name);
  const submit = page.getByRole("button", { name: `${action} with a passkey` });
  await expect(submit).toBeEnabled();
  await submit.evaluate((button: HTMLButtonElement, value) => {
    const field = button.form?.elements.namedItem("code");
    if (!(field instanceof HTMLInputElement)) throw new Error("Missing enrollment code field");
    field.value = value;
    try {
      button.click();
    } finally {
      field.value = "";
    }
  }, code);
}

async function setup(page: Page, code: string) {
  const root = await page.request.get("/", { maxRedirects: 0 });
  expect(root.headers()["location"], "expected the standalone Filament host").toBe("/filament");
  await page.goto("/");
  await expect(page.getByText("You have no spools yet.")).toBeVisible();
  await expect(page.getByRole("link", { name: "Add a spool" })).toHaveCount(0);
  await guestNavigation(page);
  await page.getByRole("main").getByRole("link", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Set up Filament" })).toBeVisible();
  await passkeys(page);
  await enroll(page, "Set up", "Ada", code);
  await expect(page.getByRole("link", { name: "Add a spool" })).toBeVisible();
  await adminSettings(page);
  const admin = await (await page.request.get(permissions)).json();
  expect(admin.role).toBe("admin");
  await emptyAi(page);
  expect((await page.request.get(clients)).status()).toBe(403);
  expect((await page.request.get("/api/filament/v1/spools")).status()).toBe(404);
  return admin.profile as string;
}

async function addSpool(admin: APIRequestContext): Promise<string> {
  const added = await admin.post(spools, {
    data: {
      custom: {
        from: null,
        values: { brand: "Acme", "filament.name": "Matte", "filament.material": "PLA", "color.name": "Moss" },
      },
      starting_weight_grams: 1000,
      bought_as: "spool",
      size: { weight: 1000, diameter: 1.75, refill: false },
      seller: "Private merchant",
      order_number: "Private order",
      lot: "Private lot",
      notes: "Private notes",
    },
  });
  expect(added.status()).toBe(201);
  return (await added.json()).spools[0].code;
}

function forged(profile: string) {
  return { "X-Prism3D-Profile": profile, "X-Prism3D-Role": "admin" };
}

async function monitor(guest: Page, code: string, adminProfile: string) {
  const headers = forged(adminProfile);
  const access = await guest.request.get(permissions, { headers });
  expect(await access.json()).toEqual({ role: "guest" });
  await deniedAi(guest, headers);
  const spool = `${spools}/${code}`;
  for (const path of [spools, spool]) {
    const read = await guest.request.get(path, { headers });
    expect(read.status()).toBe(200);
    expect(read.headers()["cache-control"]).toBe("private, no-store");
    const body = await read.text();
    expect(body).toContain(code);
    expect(body).not.toContain("Private");
    if (path === spool) {
      const detail = JSON.parse(body);
      expect(detail).toMatchObject({ lot: null, bought_as: null });
      expect(detail.history).toEqual([
        { kind: "added", at: expect.any(String), detail: { grams: 1000, remaining_grams: 1000 } },
      ]);
    }
  }
  const write = await guest.request.post(`${spool}/weight`, { headers, data: { remaining_grams: 500 } });
  expect(write.status()).toBe(403);
  await guest.goto(`/filament/spools/${code}`);
  await expect(guest.getByRole("heading", { name: "Moss" })).toBeVisible();
  await expect(guest.getByRole("region", { name: "Weight" })).toContainText("1,000 g left");
  await expect(guest.getByRole("form", { name: "Update weight" })).toHaveCount(0);
  await expect(guest.getByRole("region", { name: "Purchase details" })).toHaveCount(0);
  await guest.goto("/filament/invoice");
  await expect(guest.getByRole("main").getByRole("link", { name: "Sign in" })).toBeVisible();
  await expect(guest.getByRole("group", { name: "Invoice file" })).toHaveCount(0);
  await expect(guest.getByRole("link", { name: /model|invoice reading settings/i })).toHaveCount(0);
}

async function requireSignIn(admin: Page, guest: Page, code: string, adminProfile: string) {
  const changed = await admin.request.post(policy, { data: { required: true } });
  expect(changed.status()).toBe(204);
  expect((await admin.request.get(clients)).status()).toBe(200);
  const headers = forged(adminProfile);
  expect((await guest.request.get(spools, { headers, maxRedirects: 0 })).status()).toBe(401);

  const logout = await admin.request.post("/logout", { maxRedirects: 0 });
  expect(logout.status()).toBe(303);
  expect((await admin.request.get(permissions)).status()).toBe(401);
  const next = `/filament/spools/${code}?from=label`;
  await admin.goto(next);
  await expect(admin.getByRole("button", { name: "Sign in with a passkey" })).toBeVisible();
  expect(new URL(admin.url()).searchParams.get("next")).toBe(next);
  await admin.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(admin).toHaveURL(next);
  await expect(admin.getByRole("region", { name: "Purchase details" })).toContainText("Private notes");
  expect((await (await admin.request.get(permissions)).json()).profile).toBe(adminProfile);
}

async function joinAndWeigh(member: Page, admin: APIRequestContext, code: string, adminProfile: string) {
  const invite = await admin.post("/api/people/invites");
  expect(invite.status()).toBe(201);
  await passkeys(member);
  const settings = "/settings?category=filament";
  await member.goto(settings);
  expect(new URL(member.url()).searchParams.get("next")).toBe(settings);
  await member.getByText("Have an invite code?").click();
  await enroll(member, "Join", "Grace", (await invite.json()).code);
  await expect(member).toHaveURL(settings);
  await expect(member.getByRole("heading", { name: "Invoice reading" })).toBeVisible();
  await member.goto(`/filament/spools/${code}`);
  const form = member.getByRole("form", { name: "Update weight" });
  await form.getByLabel(/what is left/i).fill("640");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(member.getByRole("region", { name: "Weight" })).toContainText("640 g left");
  const purchase = member.getByRole("region", { name: "Purchase details" });
  await expect(purchase.getByText("Private lot")).toBeVisible();
  await expect(purchase.getByText("Spool", { exact: true })).toBeVisible();
  const saved = await admin.get(`${spools}/${code}`);
  expect(await saved.json()).toMatchObject({
    remaining_grams: 640,
    bought_as: "spool",
    lot: "Private lot",
    seller: "Private merchant",
    notes: "Private notes",
  });

  const headers = forged(adminProfile);
  const access = await (await member.request.get(permissions, { headers })).json();
  expect(access.role).toBe("member");
  expect(access.profile).not.toBe(adminProfile);
  await emptyAi(member);
  expect((await member.request.get(clients, { headers })).status()).toBe(403);
  expect((await member.request.get("/api/filament/spoolman/addresses", { headers })).status()).toBe(403);
  const reopen = await member.request.post(policy, { headers, data: { required: false } });
  expect(reopen.status()).toBe(403);
  return access;
}

async function createAndReopenSpool(page: Page) {
  const color = "Harbor blue sample";
  await page.goto("/filament/spools/new?custom");
  await page.getByRole("radio", { name: /^Blank/ }).check();
  const fields = {
    Brand: "Fixture",
    Product: "Matte",
    Material: "PLA",
    "Color name": color,
    Hex: "316e93",
    "Starting weight": "750",
  };
  for (const [label, value] of Object.entries(fields)) {
    await page.getByLabel(label, { exact: true }).fill(value);
  }
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByRole("heading", { name: color, exact: true })).toBeVisible();
  const saved = page.url();

  await page.getByRole("link", { name: "← My spools", exact: true }).click();
  await page.getByRole("link", { name: color, exact: true }).click();
  await expect(page).toHaveURL(saved);
  const reading = remainingWeight(page.getByRole("region", { name: "Weight", exact: true }));
  await expect(reading).toBeVisible();
  await expect(reading).toHaveAttribute("value", "750");
}

test("standalone Filament Help lists its installed groups and links out to Printers without contacting the site", async ({
  page,
}) => {
  await page.goto("/filament");
  const check = await onlyAppOrigin(page);
  const about = page.getByRole("button", { name: "About Filament" });
  await about.focus();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Prism3D on GitHub" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Help", exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL("/help");
  const main = page.getByRole("main");
  for (const name of ["General", "Filament", "Settings"]) {
    await expect(main.getByRole("region", { name }).getByRole("link").first()).toBeVisible();
  }
  await expect(main.getByRole("region")).toHaveCount(3);
  await main.getByRole("region", { name: "Filament" }).getByRole("link", { name: "Find a spool" }).click();
  const article = main.getByRole("article");
  const exit = article.locator('a[data-help="printers.fleet"]');
  await expect(exit).toHaveAttribute("target", "_blank");
  await expect(exit).toHaveAttribute("href", "https://prism3d.app/docs/printers/fleet/#search-by-name-or-model");
  await article.locator('a[href="/help/filament/labels"]').click();
  await expect(page).toHaveURL("/help/filament/labels");
  await article.getByRole("img").evaluate((image: HTMLImageElement) => image.decode());
  check();
});

// Setup consumes the deployment's only code. Exercise the entire transition on one disposable installation.
test("standalone Filament enforces Guest, Admin and Member access across sign-in changes", async ({
  page,
  browser,
  baseURL,
}) => {
  const setupCode = process.env["FILAMENT_SETUP_CODE"];
  if (!setupCode || !baseURL || new URL(baseURL).hostname !== "localhost") {
    throw new Error("Run standalone.config.ts with FILAMENT_SETUP_CODE from the disposable standalone service.");
  }
  const checkAdmin = watchAbsentServices(page);
  const admin = await test.step("bootstrap the first Admin with a passkey", () => setup(page, setupCode));
  await test.step("reopen a newly saved standalone spool and see its Filament weight reading", () =>
    createAndReopenSpool(page));
  const code = await addSpool(page.request);
  const visitor = await browser.newContext({ baseURL });
  const other = await visitor.newPage();
  const checkMember = watchAbsentServices(other);
  try {
    await test.step("monitor stock as a Guest without seeing purchases or changing weight", () =>
      monitor(other, code, admin));
    const basic = await test.step("a Guest can monitor but cannot start or finish drying", () =>
      guestDrying(page, other, code));
    const member = await withDryer(page, "standalone", async (binding) => {
      await test.step("a Guest can monitor only bound dryer readings", () => monitorDryer(other, binding, "guest"));
      await other.setViewportSize({ width: 1280, height: 900 });
      await test.step("require sign-in, sign out and return to a deep link with the same passkey", () =>
        requireSignIn(page, other, code, admin));
      const access = await test.step("join as a Member and maintain stock without administering the service", () =>
        joinAndWeigh(other, page.request, code, admin));
      await test.step("open personal settings from the phone menu", () => memberSettings(other));
      await test.step("a Member can monitor but not change dryer sensors", () =>
        monitorDryer(other, binding, "member"));
      await test.step("a replacement source cannot inherit the dryer link", () => replaceSource(page, binding));
      return access;
    });
    await test.step("finish an overrun and record an early finish without Home Assistant", () =>
      manualDrying(other, basic, code));
    await invoiceFlow(page, other);
    checkAdmin();
    checkMember();
    await test.step("suspend the Member and deny the existing session", async () => {
      const suspend = await page.request.put(`/api/people/${member.profile}/access`, {
        data: { role: "suspended", version: member.version },
      });
      expect(suspend.status()).toBe(204);
      const read = await other.request.get(`${spools}/${code}`, { headers: forged(admin), maxRedirects: 0 });
      expect(read.status()).toBe(401);
      await deniedAi(other, forged(admin));
      // The existing tab may already be redirecting after a background 401.
      // Use the same suspended session to follow a bookmark in a fresh tab.
      const bookmark = await visitor.newPage();
      await bookmark.goto(`/filament/spools/${code}`);
      await expect(bookmark.getByRole("button", { name: "Sign in with a passkey" })).toBeVisible();
      await expect(bookmark.getByRole("heading", { name: "Moss" })).toHaveCount(0);
    });
  } finally {
    await visitor.close();
  }
});
