import { expect, type Page } from "@playwright/test";

/** Exercise real Host enrollment in a fresh standalone sandbox without a hardware key. */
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
