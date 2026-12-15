import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

test("the person who set the workshop up invites someone, then withdraws the invite", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings");
  const people = page.locator("section.people");
  const me = people.getByRole("article").filter({ hasText: "· You" });
  await expect(me).toContainText("Ada");
  await expect(me).toContainText("Signs in with Sandbox");

  await people.getByRole("button", { name: "Create invite code" }).click();
  const shown = people.getByRole("status");
  await expect(shown.locator("code")).toHaveText(/^[A-Z2-9]{4}-[A-Z2-9]{4}-[A-Z2-9]{4}$/);
  await expect(shown.locator("code")).toBeInViewport();
  const open = people.getByRole("article").filter({ hasText: "Invite code" });
  await expect(open).toHaveCount(1);

  await open.getByRole("button", { name: "Withdraw" }).click();
  await expect(open).toHaveCount(0);
});

test("an account the workshop does not know is asked for an invite code", async ({ page }) => {
  await page.goto("/login?error=unknown");
  await expect(page.getByRole("alert")).toContainText("not part of this workshop");
  const code = page.getByRole("textbox", { name: "Invite code" });
  await expect(code).toBeVisible();
  await expect(page.getByRole("button", { name: "Join with Sandbox" })).toBeVisible();
});
