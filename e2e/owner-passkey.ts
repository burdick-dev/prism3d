import { expect, type Page } from "@playwright/test";

/** Exercise real Host enrollment in a fresh sandbox without a hardware key. */
export async function enroll(page: Page, action: "Set up" | "Join", name: string, code: string) {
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
  await page.getByRole("textbox", { name: "Your name" }).fill(name);
  const submit = page.getByRole("button", { name: `${action} with a passkey`, exact: true });
  await expect(submit).toBeEnabled();
  // Keep the one-time code out of locator diagnostics and failed-test snapshots.
  await submit.evaluate((button: HTMLButtonElement, value) => {
    const field = button.form?.elements.namedItem("code");
    if (!(field instanceof HTMLInputElement)) throw new Error("Missing enrollment code");
    field.value = value;
    try {
      button.click();
    } finally {
      field.value = "";
    }
  }, code);
}

export async function joinWorkshop(admin: Page, member: Page, name: string, destination: string) {
  const invite = await admin.request.post("/api/people/invites");
  expect(invite.status()).toBe(201);
  const code: unknown = (await invite.json()).code;
  if (typeof code !== "string") throw new Error("Missing workshop invite");
  await member.goto(destination);
  await member.getByText("Have an invite code?").click();
  await enroll(member, "Join", name, code);
  await expect(member).toHaveURL(destination);
  const permissions = await member.request.get("/api/session/permissions");
  expect(permissions.status()).toBe(200);
  const { role, profile, version } = await permissions.json();
  expect(role).toBe("member");
  if (typeof profile !== "string" || typeof version !== "number") throw new Error("Missing Member grant");
  return { profile, version };
}
