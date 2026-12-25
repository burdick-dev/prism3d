import { expect, type Page } from "@playwright/test";
import { chromiumForSetup } from "./chromium-for-setup";
import { hosts, machines, ownerRows } from "./owner-database";
import { enroll } from "./owner-passkey";
import { ownerSandbox, ownerState } from "./owner-session";
import { releaseManifest } from "./release-document";
import { setUpWorkshop } from "./sign-in";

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
      await enroll(page, "Set up", "Ada", code);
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
    expect((await releaseManifest(page)).apps.map(({ id }) => id).sort()).toEqual([owner, "help", "settings"].sort());
    await verifyStores(page, owner, access.profile);
    process.env[ownerState] = JSON.stringify(await page.context().storageState());
  } finally {
    await browser.close();
  }
  return () => {
    delete process.env[ownerState];
  };
}
