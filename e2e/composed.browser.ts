import { expect, type Page, test } from "@playwright/test";
import { composedState } from "./composed-setup.config";
import { restartWorkshopOwner } from "./owner-database";
import { joinWorkshop } from "./owner-passkey";
import { replaceSource, withDryer } from "./place-sensors";
import { expectProductionPlaceholder } from "./production-placeholder";
import { expectDefaultLocalLibrary } from "./projects-release-storage";
import { addDiscoverCommunity, openDiscoverSettings } from "./projects-settings";
import { releaseManifest } from "./release-document";
import { required } from "./required";
import { destinations } from "./shell-navigation";
import { signIn } from "./sign-in";
import { remainingWeight } from "./spool-reading";
import { expectLiveSlotSpool, openSlotDetails, slotPrinter } from "./workshop-spool";

const admitted = test.extend<{ visitor: Page }>({
  async storageState({ baseURL }, use) {
    if (baseURL !== `http://localhost:${process.env["PRISM3D_E2E_PORT"]}`) {
      throw new Error("The composed session belongs to its disposable Workshop sandbox.");
    }
    await use(JSON.parse(required(process.env[composedState], "the composed sandbox session")));
  },
  async visitor({ browser, baseURL }, use) {
    const page = await browser.newPage({
      baseURL: required(baseURL, "the Workshop URL"),
      storageState: { cookies: [], origins: [] },
    });
    try {
      await use(page);
    } finally {
      await page.close();
    }
  },
});

test("one Host sign-in returns to a Library bookmark and opens the installed Workshop apps", async ({ page }) => {
  const bookmark = "/library/import?source=listing";
  await page.goto(bookmark);
  expect(new URL(page.url()).searchParams.get("next")).toBe(bookmark);
  await page.getByRole("link", { name: "Continue with Sandbox" }).click();
  await expect(page).toHaveURL(bookmark);
  await expect(page.getByRole("heading", { name: "Import 3MF" })).toBeVisible();
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual([
    "printers",
    "filament",
    "projects",
    "production",
    "help",
    "settings",
  ]);

  const sidebar = page.getByRole("complementary");
  const nav = sidebar.getByRole("navigation", { name: "Main" });
  await expect.poll(() => destinations(nav)).toEqual(["/", "/filament", "/library", "/workspace", "/production"]);

  for (const [label, path, heading] of [
    ["Printers", "/", "Printers"],
    ["Filament", "/filament/spools", "Filament"],
    ["Library", "/library", "Library"],
    ["Workspace", "/workspace", "Workspace"],
    ["Production", "/production", "Production"],
    ["Help", "/help", "Help"],
    ["Settings", "/settings", "Settings"],
  ] as const) {
    const link = sidebar.getByRole("link", { name: label, exact: true });
    await link.click();
    await expect(page).toHaveURL(path);
    await expect(link).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("main").getByRole("heading", { name: heading, exact: true })).toBeVisible();
  }
});

admitted("one failed Help publication leaves the other installed groups readable", async ({ page }) => {
  await page.route("**/filament/assets/apps/filament/help/index.json", (route) => route.fulfill({ status: 503 }), {
    times: 1,
  });
  await page.goto("/help");
  const main = page.getByRole("main");
  const filament = main.getByRole("region", { name: "Filament" });
  await expect(filament.getByRole("alert")).toBeVisible();
  for (const name of ["General", "Printers", "Library", "Production", "Settings"]) {
    await expect(main.getByRole("region", { name }).getByRole("listitem").first()).toBeVisible();
  }
  await filament.getByRole("button", { name: "Try again" }).click();
  await expect(filament.getByRole("listitem").first()).toBeVisible();
  await expect(main.getByRole("alert")).toHaveCount(0);
});

admitted(
  "Printers receives a live Filament weight update and reopens the same spool after restart",
  async ({ page, visitor }) => {
    const { printer, code, path } = await expectLiveSlotSpool(page);
    await page.goto("about:blank");
    await restartWorkshopOwner("prism3d");
    // A new browser cannot satisfy these checks with the original page's cached slot or session.
    await signIn(visitor);
    const printers = await visitor.request.get("/api/printers");
    expect(printers.status()).toBe(200);
    expect(await printers.json()).toContainEqual(expect.objectContaining({ id: printer, name: slotPrinter }));
    const slot = await openSlotDetails(visitor);
    await expect(remainingWeight(slot)).toHaveAttribute("value", "642.5");
    const link = slot.getByRole("link", { name: "Open spool →", exact: true });
    await expect(link).toHaveAttribute("href", path);
    const placement = await visitor.request.get("/api/filament/printer-slot", {
      params: { printer, holder: "external:1" },
    });
    expect(placement.status()).toBe(200);
    expect(await placement.json()).toMatchObject({ placed: { code } });
    await link.click();
    await expect(visitor).toHaveURL(path);
    const spool = await visitor.request.get(`/api${path}`);
    expect(spool.status()).toBe(200);
    expect(await spool.json()).toMatchObject({ remaining_grams: 642.5 });
  },
);

admitted("Host source settings link a real Filament dryer and reject a stale source", async ({ page }) => {
  await withDryer(page, "bundled", (binding) => replaceSource(page, binding));
});

admitted("Projects Discover opens its real contribution in Workshop Settings", async ({ page }) => {
  await page.goto("/library/discover");
  await openDiscoverSettings(page);
  await expect(page.getByRole("region", { name: "Storage locations" })).toBeVisible();
  await expectDefaultLocalLibrary(page);
});

async function readSettings(page: Page, path: string): Promise<unknown> {
  const response = await page.request.get(path, { maxRedirects: 0 });
  expect(response.status(), path).toBe(200);
  return response.json();
}

admitted(
  "a Member can save a personal fleet view but cannot change Workshop policy",
  async ({ page: admin, visitor: member }) => {
    await admin.goto("/settings");
    await expect(admin.getByRole("switch", { name: "Require sign-in" })).toBeChecked();
    await expect(admin.getByRole("button", { name: "Create invite code" })).toBeVisible();
    const { profile } = await joinWorkshop(admin, member, "Morgan", "/settings");
    await expect(member.getByRole("heading", { name: "Appearance" })).toBeVisible();
    await expect(member.getByRole("switch", { name: "Require sign-in" })).toHaveCount(0);
    await expect(member.getByRole("button", { name: "Create invite code" })).toHaveCount(0);
    const policy = "/api/sign-in-policy";
    expect((await member.request.post(policy, { data: { required: false } })).status()).toBe(403);
    expect(await readSettings(admin, policy)).toEqual({ required: true });

    for (const page of [admin, member]) {
      const categories = page.getByRole("navigation", { name: "Settings categories" });
      await categories.getByRole("link", { name: "Printers" }).click();
      await expect(page.getByRole("button", { name: "Default view: Cards" })).toBeVisible();
    }
    await expect(admin.getByRole("region", { name: "Print history" })).toBeVisible();
    await expect(member.getByRole("region", { name: "Print history" })).toHaveCount(0);
    await member.getByRole("button", { name: "Default view: Cards" }).click();
    await member.getByRole("dialog", { name: "Default view" }).getByRole("button", { name: "Compact" }).click();
    const saved = member.getByRole("button", { name: "Default view: Compact" });
    await expect(saved).toBeVisible();
    await member.reload();
    await expect(saved).toBeVisible();
    const path = "/api/printers/display-preference";
    expect(await readSettings(member, path)).toEqual({ default_view: "compact", profile_scope: profile });
    expect(await readSettings(admin, path)).toMatchObject({ default_view: "cards" });
  },
);

admitted(
  "Library Settings restores a Member's private community after Projects restarts without granting Storage administration",
  async ({ page: admin, visitor: member }) => {
    await joinWorkshop(admin, member, "Ari", "/settings?category=projects");
    await expect(member.getByRole("heading", { name: "Discover communities" })).toBeVisible();
    await expect(member.getByRole("region", { name: "Storage locations" })).toHaveCount(0);
    expect((await member.request.get("/api/projects/storage/settings")).status()).toBe(403);
    const community = { name: "Model club", domain: "models.example", custom: true };
    const remove = await addDiscoverCommunity(member, community.name, community.domain);
    await member.goto("about:blank");
    await restartWorkshopOwner("projects");
    await member.goto("/library/discover");
    await openDiscoverSettings(member);
    await expect(remove).toBeVisible();
    const path = "/api/projects/discover/settings";
    expect(await readSettings(member, path)).toMatchObject({ communities: expect.arrayContaining([community]) });
    expect(await readSettings(admin, path)).toMatchObject({
      communities: expect.not.arrayContaining([expect.objectContaining({ domain: community.domain })]),
    });
  },
);

const queue = "/api/production/queue";

async function expectEmptyQueue(page: Page) {
  const response = await page.request.get(queue, { maxRedirects: 0 });
  expect(response.status()).toBe(200);
  expect(response.headers()["cache-control"]).toBe("private, no-store");
  expect(await response.json()).toEqual([]);
}

admitted(
  "the Production placeholder ships with a read-only queue that follows current Workshop access",
  async ({ page: admin, visitor }) => {
    const headers = { "X-Prism3D-Role": "admin" };
    expect((await visitor.request.get(queue, { headers, maxRedirects: 0 })).status()).toBe(401);
    await expectEmptyQueue(admin);
    expect((await admin.request.post(queue)).status()).toBe(405);

    const { profile, version } = await joinWorkshop(admin, visitor, "Robin", "/production");
    await expectProductionPlaceholder(visitor);
    await expectEmptyQueue(visitor);
    const revoke = await admin.request.put(`/api/people/${profile}/access`, { data: { role: "suspended", version } });
    expect(revoke.status()).toBe(204);
    // Any grant revision invalidates a session. Prove this was a suspension, not just a stale cookie.
    const roster = await admin.request.get("/api/people");
    expect(roster.status()).toBe(200);
    expect((await roster.json()).people).toContainEqual(expect.objectContaining({ id: profile, suspended: true }));
    expect((await visitor.request.get(queue, { headers, maxRedirects: 0 })).status()).toBe(401);
    await expectEmptyQueue(admin);
  },
);
