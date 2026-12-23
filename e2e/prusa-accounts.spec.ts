import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const base = "/api/connected-accounts/prusa";
const saved = {
  id: "28acbbdb-c76b-456e-baae-214028e1f124",
  name: "Home Prusa",
  revision: "1a0b64de-f8cb-4586-9a91-d5102d215b52",
  status: "connected",
  checked_at: "2026-12-20T12:00:00Z",
  printables_verified: false,
  prusa_connect_verified: false,
};
const account = { id: saved.id, revision: saved.revision };
const personal = { id: "1", organization_id: null };
const team = { id: "1", organization_id: "42" };
const studio = { ...personal, name: "Studio XL", model: "XL", online: true, state: "IDLE" };
const lab = { ...studio, ...team, name: "Lab XL" };
const added = { ...studio, id: "2", name: "Already here", already_added: true };
const authorize = "https://mcp.prusa3d.com/authorize?response_type=code&state=fixture";

async function openPrusa(page: Page) {
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByRole("combobox", { name: "Printer type" }).click();
  await page.getByRole("option", { name: /Prusa Connect/ }).click();
}

async function fakeConsent(page: Page, destination: "general" | "printers") {
  const { origin } = new URL(page.url());
  const query = `prusa=connected&prusa_id=${saved.id}`;
  const returned = destination === "general" ? `/settings?category=general&${query}#connected-accounts` : `/?${query}`;
  const other = { ...saved, name: "Garage Prusa", id: "db0b40af-1389-4918-9ebe-a33337635d4e" };
  let connections = [other];
  await page.context().route(
    (url) => url.origin !== origin,
    (route) => {
      if (route.request().url() !== authorize) return route.abort();
      connections = [other, saved];
      return route.fulfill({
        contentType: "text/html",
        body: `<a href="${origin}${returned}">Return to Prism3D</a>`,
      });
    },
  );
  await page.route(`**${base}`, (route) => route.fulfill({ json: { enabled: true, connections } }));
  await page.route(`**${base}/connect`, (route) => {
    expect(route.request().postDataJSON()).toEqual({ name: saved.name, return_to: destination });
    return route.fulfill({ json: { authorization_url: authorize } });
  });
  await page.route(`**${base}/printers`, (route) => {
    expect(route.request().postDataJSON()).toEqual(account);
    return route.fulfill({ json: { printers: [studio], truncated: false } });
  });
}

test("a failed printer lookup can be retried without reconnecting Prusa", async ({ page }) => {
  await signIn(page);
  const { origin } = new URL(page.url());
  await page.context().route(
    (url) => url.origin !== origin,
    (route) => route.abort(),
  );
  const reconnects: string[] = [];
  await page.route(`**${base}/connect`, (route) => {
    reconnects.push(route.request().method());
    return route.abort();
  });
  await page.route(`**${base}`, (route) => route.fulfill({ json: { enabled: true, connections: [saved] } }));
  let limited = true;
  await page.route(`**${base}/printers`, (route) => {
    if (limited) return route.fulfill({ status: 429 });
    return route.fulfill({
      json: {
        printers: [{ id: "p2", organization_id: "42", name: "Garage", model: "MK4S", online: false, state: null }],
        truncated: false,
      },
    });
  });
  await page.goto("/settings?category=general#connected-accounts");
  const row = page.getByRole("group", { name: saved.name });
  const manage = row.getByRole("button", { name: "Manage" });
  await manage.click();
  const dialog = page.getByRole("dialog", { name: saved.name });
  await dialog.getByRole("button", { name: "Check for new printers" }).click();
  const retry = dialog.getByRole("button", { name: "Retry printer check" });
  await expect(retry).toBeVisible();
  limited = false;
  await retry.click();
  await dialog.getByRole("button", { name: "Review printers" }).click();
  await expect(
    page.getByRole("list", { name: /Organization.*42/ }).getByRole("checkbox", { name: "Garage" }),
  ).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(manage).toBeFocused();
  await manage.click();
  await expect(dialog.getByRole("button", { name: "Test connection" })).toBeEnabled();
  await expect(dialog.getByRole("button", { name: "Reconnect", exact: true })).toHaveCount(0);
  expect(reconnects).toEqual([]);
});

for (const width of [390, 1356]) {
  test(`Prusa Connect is ready by default in General and Library links to it at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await signIn(page);
    // Exercise the real account status endpoint, but never start a live sign-in.
    const attempts: string[] = [];
    await page.route(`**${base}/connect`, (route) => {
      attempts.push(route.request().method());
      return route.abort();
    });
    await page.goto("/settings?category=projects");
    await page.getByRole("link", { name: "Manage connected accounts" }).click();
    const card = page.getByRole("region", { name: "Connected accounts" });
    await expect(card).toBeFocused();
    await expect(page.getByRole("heading", { name: "Appearance" })).toBeVisible();
    const row = card.getByRole("group", { name: "Prusa Connect" });
    const connect = row.getByRole("button", { name: "Connect", exact: true });
    await expect(connect).toBeInViewport();
    await connect.click();
    const dialog = page.getByRole("dialog", { name: "Prusa account" });
    await expect(dialog.getByRole("textbox", { name: "Connection name" })).toBeVisible();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(connect).toBeFocused();
    expect(attempts).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });

  test(`Prusa sign-in discovers printers only for the returned connection at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await signIn(page);
    await fakeConsent(page, "general");
    await page.goto("/settings");
    const card = page.getByRole("region", { name: "Connected accounts" });
    await expect(card.getByRole("link", { name: "Manage connected accounts" })).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Appearance" })).toBeVisible();
    await card.getByRole("group", { name: "Another Prusa account" }).getByRole("button", { name: "Connect" }).click();
    await expect(page).toHaveURL(`${new URL(page.url()).origin}/settings`);
    await page.getByRole("textbox", { name: "Connection name" }).fill(saved.name);
    await page.getByRole("button", { name: /Connect on Prusa/ }).click();
    await expect(page).toHaveURL(authorize);
    await page.getByRole("link", { name: "Return to Prism3D" }).click();
    const dialog = page.getByRole("dialog", { name: saved.name });
    await dialog.getByRole("button", { name: "Review printers" }).click();
    const choice = dialog.getByRole("checkbox", { name: /Studio XL/ });
    await expect(choice).toBeVisible();
    await expect(choice).not.toBeChecked();
    await expect(page).not.toHaveURL(/prusa_id/);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.keyboard.press("Escape");
    await page.reload();
    await expect(page.getByRole("group", { name: saved.name })).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });

  test(`Add printer returns from consent to explicit selection at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await signIn(page);
    await fakeConsent(page, "printers");
    await openPrusa(page);
    await page.getByRole("button", { name: /Connect another/ }).click();
    await page.getByRole("textbox", { name: "Connection name" }).fill(saved.name);
    await page.getByRole("button", { name: /Sign in on Prusa/ }).click();
    await expect(page).toHaveURL(authorize);
    await page.getByRole("link", { name: "Return to Prism3D" }).click();
    const choice = page.getByRole("checkbox", { name: /Studio XL/ });
    await expect(choice).toBeVisible();
    await expect(choice).not.toBeChecked();
    await expect(page.getByRole("button", { name: "Test selected" })).toBeDisabled();
    await expect(page).not.toHaveURL(/prusa_id/);
    await page.getByRole("button", { name: "Cancel" }).click();
    await expect(page.getByRole("button", { name: "Add printer" }).first()).toBeVisible();
  });

  test(`reuse a connection, retry only failures and confirm the passing count at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await signIn(page);
    const { origin } = new URL(page.url());
    await page.context().route(
      (url) => url.origin !== origin,
      (route) => route.abort(),
    );
    await page.route(`**${base}`, (route) => route.fulfill({ json: { enabled: true, connections: [saved] } }));
    await page.route(`**${base}/printers`, (route) => {
      expect(route.request().postDataJSON()).toEqual(account);
      return route.fulfill({ json: { printers: [studio, lab, added], truncated: false } });
    });
    let retry = false;
    await page.route(`**${base}/test-printers`, (route) => {
      expect(route.request().postDataJSON()).toEqual({ ...account, printers: retry ? [team] : [personal, team] });
      const results = retry
        ? [{ ...team, status: "passed", proof: "team-review" }]
        : [
            { ...personal, status: "passed", proof: "personal-review" },
            { ...team, status: "offline" },
          ];
      retry = true;
      return route.fulfill({ json: { results } });
    });
    await page.route(`**${base}/enroll`, (route) => {
      expect(route.request().postDataJSON()).toEqual({
        ...account,
        printers: [
          { ...personal, name: studio.name, location: null, proof: "personal-review" },
          { ...team, name: "Blue", location: "Office", proof: "team-review" },
        ],
      });
      return route.fulfill({ status: 204 });
    });
    await openPrusa(page);
    await page.getByRole("button", { name: /Home Prusa/ }).click();
    await expect(page.getByText("Already added")).toBeVisible();
    await expect(page.getByRole("checkbox")).toHaveCount(2);
    await page.getByRole("button", { name: "Select all available" }).click();
    await page.getByRole("button", { name: "Test selected" }).click();
    await expect(page.getByRole("button", { name: "Continue with 1 printer" })).toBeVisible();
    await page.getByRole("button", { name: "Retry failed check" }).click();
    await page.getByRole("button", { name: "Continue with 2 printers" }).click();
    const group = page.getByRole("group", { name: /Lab XL.*42/ });
    await group.getByRole("textbox", { name: "Printer name" }).fill("Blue");
    await group.getByRole("textbox", { name: /Location/ }).fill("Office");
    await page.getByRole("button", { name: "Review", exact: true }).click();
    await expect(page.getByText(/Office.*Home Prusa.*42/)).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.getByRole("button", { name: "Add 2 printers" }).click();
    await expect(page.getByText(/2 printers added for your profile/)).toBeVisible();
    await page.getByRole("link", { name: "Done" }).click();
    await expect(page.getByRole("button", { name: "Add printer" }).first()).toBeVisible();
  });
}
