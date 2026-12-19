import { expect, type Locator, test } from "@playwright/test";
import { signIn } from "./sign-in";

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
