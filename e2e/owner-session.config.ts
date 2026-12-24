import { expect, type Page } from "@playwright/test";
import { chromiumForSetup } from "./chromium-for-setup";
import { ownerSandbox, ownerState } from "./owner-session";
import { releaseManifest } from "./release-document";
import { setUpWorkshop } from "./sign-in";

async function createAdmin(page: Page, code: string) {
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
  await page.getByRole("textbox", { name: "Your name" }).fill("Ada");
  const setup = page.getByRole("button", { name: "Set up with a passkey", exact: true });
  await expect(setup).toBeEnabled();
  // Keep the one-time setup code out of locator diagnostics and files.
  await setup.evaluate((button: HTMLButtonElement, value) => {
    const field = button.form?.elements.namedItem("code");
    if (!(field instanceof HTMLInputElement)) throw new Error("Missing owner sandbox setup field");
    field.value = value;
    try {
      button.click();
    } finally {
      field.value = "";
    }
  }, code);
}

export default async function setupOwner() {
  const { owner, baseURL, code } = ownerSandbox();
  const browser = await chromiumForSetup();
  try {
    const page = await browser.newPage({ baseURL });
    if (owner === "printers") {
      await setUpWorkshop(page, code);
    } else {
      const path = owner === "filament" ? "/filament/spools" : "/library";
      await page.goto(`/login?next=${path}`);
      await createAdmin(page, code);
      await expect(page).toHaveURL(path);
      if (owner === "filament") {
        // Use the same access policy as the bundled owner scenarios had.
        const policy = await page.request.post("/api/sign-in-policy", { data: { required: true } });
        expect(policy.status()).toBe(204);
      }
    }
    const session = await page.request.get("/api/session/permissions");
    expect(session.status()).toBe(200);
    expect(await session.json()).toMatchObject({ role: "admin" });
    expect((await releaseManifest(page)).apps.map(({ id }) => id).sort()).toEqual([owner, "settings"]);
    process.env[ownerState] = JSON.stringify(await page.context().storageState());
  } finally {
    await browser.close();
  }
  return () => {
    delete process.env[ownerState];
  };
}
