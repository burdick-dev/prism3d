import { expect } from "@playwright/test";
import { test } from "./fixture";
import { categories } from "./settings-assertions";

const exact = { exact: true };

test("Settings preloads Projects account availability on a Library bookmark without exposing the account pane", async ({
  host,
}) => {
  const { page, prefix } = host;
  const path = `${prefix}/contributions`;
  const account = page.waitForResponse(
    (reply) => new URL(reply.url()).pathname === `${path}/api/projects/community-accounts/myminifactory`,
  );
  await host.openSettings("projects");
  await expect(categories(page).getByRole("link")).toHaveText(["General", "Library", "Storage"]);
  const config = page.getByRole("heading", { name: "Project configuration", ...exact });
  await expect(config).toBeVisible();
  expect((await account).status()).toBe(200);
  const connected = page.getByRole("region", { name: "Connected accounts", ...exact });
  const myMiniFactory = connected.getByRole("group", { name: "MyMiniFactory", ...exact });
  await expect(myMiniFactory).toBeHidden();
  await page.getByRole("link", { name: "Manage connected accounts", ...exact }).click();
  await expect(page).toHaveURL(`${path}/settings?category=general#connected-accounts`);
  await expect(connected).toBeFocused();
  await expect(myMiniFactory).toBeVisible();
  await expect(config).toBeHidden();
});
