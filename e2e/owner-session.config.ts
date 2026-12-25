import { expect, type Page } from "@playwright/test";
import { chromiumForSetup } from "./chromium-for-setup";
import { hosts, machines, ownerRows } from "./owner-database";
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

// Check the new administrator against the selected Host store. Each app
// separately verifies its own data, not just a healthy database service.
async function verifyStores(page: Page, owner: keyof typeof hosts, profile: unknown) {
  if (typeof profile !== "string") throw new Error("Missing owner profile");
  expect(ownerRows(hosts[owner], (uuid) => `select ${uuid("id")} as id, workshop_role from profiles`)).toEqual([
    { id: profile.replaceAll("-", ""), workshop_role: "admin" },
  ]);
  if (owner !== "printers") return;
  const policy = await page.request.get("/api/printers/recording-policy");
  expect(policy.status()).toBe(200);
  const { revision } = await policy.json();
  if (typeof revision !== "string") throw new Error("Missing policy revision");
  expect(ownerRows(machines, (uuid) => `select ${uuid("revision")} as revision from print_recording_policy`)).toEqual([
    { revision: revision.replaceAll("-", "") },
  ]);
  console.log(`Verified Host and Machines on ${process.env["PRISM3D_E2E_ENGINE"]}`);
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
    const access = await session.json();
    expect(access).toMatchObject({ role: "admin" });
    expect((await releaseManifest(page)).apps.map(({ id }) => id).sort()).toEqual([owner, "settings"]);
    await verifyStores(page, owner, access.profile);
    process.env[ownerState] = JSON.stringify(await page.context().storageState());
  } finally {
    await browser.close();
  }
  return () => {
    delete process.env[ownerState];
  };
}
