import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

const path = "/api/projects/community-accounts/myminifactory";
const authorize = "https://auth.myminifactory.com/web/authorize?response_type=code&scope=basic";
const settings = "/settings?category=projects";
const returned = `${settings}&community=connected#community-accounts`;
const empty = { enabled: true, status: "not_connected", checked_at: null, revision: "0" };
const saved = { enabled: true, status: "connected", checked_at: 1_735_732_800, revision: "saved" };

test("on a phone MyMiniFactory sign-in stays in this tab and disconnect requires confirmation", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signIn(page);
  const { origin } = new URL(page.url());
  let account: typeof empty | typeof saved = empty;
  // Block all external traffic, including a mistaken popup or an unexpected sign-in address.
  await page.context().route(
    (url) => url.origin !== origin,
    (route) => {
      if (route.request().url() !== authorize) return route.abort();
      return route.fulfill({ contentType: "text/html", body: `<a href="${origin}${returned}">Return to Prism3D</a>` });
    },
  );
  await page.route(`**${path}`, (route) => route.fulfill({ json: account }));
  await page.route(`**${path}/connect`, (route) => {
    expect(route.request().postDataJSON()).toEqual({ revision: "0" });
    return route.fulfill({ json: { authorization_url: authorize } });
  });
  await page.route(`**${path}/disconnect`, (route) => {
    expect(route.request().postDataJSON()).toEqual({ revision: "saved" });
    account = empty;
    return route.fulfill({ status: 204 });
  });
  await page.goto(settings);
  await page.getByRole("link", { name: "Manage connected accounts" }).click();
  const row = page.getByRole("group", { name: "MyMiniFactory" });
  const connect = row.getByRole("button", { name: "Connect", exact: true });
  await connect.click();
  const dialog = page.getByRole("dialog", { name: /MyMiniFactory/ });
  await expect(dialog.getByText(/private data.*on your behalf/i)).toBeVisible();
  await dialog.getByRole("button", { name: /on MyMiniFactory/i }).click();
  await expect(page).toHaveURL(authorize);
  account = saved;
  await page.getByRole("link", { name: "Return to Prism3D" }).click();
  await expect(page).toHaveURL(`${origin}/settings?category=general#connected-accounts`);
  await expect(row.getByText("Connected", { exact: true })).toBeInViewport();
  const disconnect = row.getByRole("button", { name: "Disconnect" });
  await disconnect.click();
  await expect(dialog.getByText(/revoke.*MyMiniFactory/i)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(disconnect).toBeFocused();
  await disconnect.click();
  await dialog.getByRole("button", { name: "Disconnect" }).click();
  await expect(connect).toBeVisible();
  await expect(row.getByText(/revoke.*MyMiniFactory/i)).toBeVisible();
  await page.getByRole("navigation", { name: "Settings categories" }).getByRole("link", { name: "Library" }).click();
  await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();
});
