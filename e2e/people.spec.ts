import { expect, type Locator, type Response, test } from "@playwright/test";
import { signIn } from "./sign-in";

const peoplePath = "/api/people";
const invitesPath = `${peoplePath}/invites`;
type InviteRef = { id: string };
type Roster = { you: string | null; people: unknown[]; invites: InviteRef[] };

test("the person who set the workshop up invites someone, then withdraws the invite", async ({ page }) => {
  await signIn(page);
  // In a short window, inserting the invite and its code can put the result below the fold.
  await page.setViewportSize({ width: 1280, height: 200 });
  const [listed] = await Promise.all([page.waitForResponse(responseTo("GET", peoplePath)), page.goto("/settings")]);
  expect(listed.status()).toBe(200);
  const { you, people: members } = (await listed.json()) as Roster;
  expect(typeof you).toBe("string");
  expect(members).toContainEqual(expect.objectContaining({ id: you, name: "Ada", sign_ins: ["Sandbox"] }));
  const people = page.locator("section.people");
  const ownActions = people.getByRole("article").filter({ has: page.getByRole("button", { name: "Add a device" }) });
  await expect(ownActions).toHaveCount(1);
  await expect(ownActions).toHaveAccessibleName("Ada");

  // Reproduce an invite made by another browser since this one loaded the roster.
  const other = await page.request.post(invitesPath);
  expect(other.status()).toBe(201);
  const { id: otherId } = (await other.json()) as InviteRef;
  try {
    const create = people.getByRole("button", { name: "Create invite code" });
    const [made, refreshed] = await Promise.all([
      page.waitForResponse(responseTo("POST", invitesPath)),
      page.waitForResponse(responseTo("GET", peoplePath)),
      create.click(),
    ]);
    expect(made.status()).toBe(201);
    expect(refreshed.status()).toBe(200);
    const { id } = (await made.json()) as InviteRef;
    const { invites } = (await refreshed.json()) as Roster;
    expect(invites).toContainEqual(expect.objectContaining({ id: otherId }));

    const shown = people.getByRole("status");
    const code = shown.locator("code");
    await expect
      .poll(() => code.evaluate((el) => /^[A-Z2-9]{4}-[A-Z2-9]{4}-[A-Z2-9]{4}$/.test(el.textContent ?? "")))
      .toBe(true);
    await expect(create).toBeEnabled();
    await expect.poll(() => viewportRatio(code)).toBe(1);
    await expect(create).toBeFocused();

    // The rows hide the one-time code and can look identical. Use this page's roster order, not the workshop's total.
    const row = invites.findIndex((invite) => invite.id === id);
    expect(row).toBeGreaterThanOrEqual(0);
    const open = people.getByRole("article").filter({ hasText: "Invite code" });
    await expect(open).toHaveCount(invites.length);
    const [withdrawn] = await Promise.all([
      page.waitForResponse(responseTo("DELETE", `${invitesPath}/${id}`)),
      open.nth(row).getByRole("button", { name: "Withdraw" }).click(),
    ]);
    expect(withdrawn.status()).toBe(204);
    await expect(shown).toHaveCount(0);
    const remaining = await page.request.get(peoplePath);
    expect(remaining.status()).toBe(200);
    const { invites: left } = (await remaining.json()) as Roster;
    expect(left.some((invite) => invite.id === otherId)).toBe(true);
    expect(left.some((invite) => invite.id === id)).toBe(false);
  } finally {
    await page.request.delete(`${invitesPath}/${otherId}`);
  }
});

function responseTo(method: string, path: string) {
  return (response: Response) => response.request().method() === method && new URL(response.url()).pathname === path;
}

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
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", "unknown");
  const code = page.getByRole("textbox", { name: "Invite code" });
  await expect(code).toBeVisible();
  await expect(page.getByRole("button", { name: "Join with Sandbox" })).toBeVisible();
});
