import type { FullConfig } from "@playwright/test";
import { chromiumForSetup } from "./chromium-for-setup";
import { verifyWorkshopDatabases } from "./owner-database";
import { required } from "./required";
import { requireWorkshopSignIn, setUpWorkshop } from "./sign-in";

export const composedState = "PRISM3D_E2E_COMPOSED_STORAGE";

export default async function setupComposed(config: FullConfig) {
  const baseURL = required(config.projects[0]?.use.baseURL, "the composed sandbox URL");
  const code = required(process.env["PRISM3D_E2E_COMPOSED_SETUP_CODE"], "the composed sandbox setup code");
  const browser = await chromiumForSetup();
  try {
    const page = await browser.newPage({ baseURL });
    await setUpWorkshop(page, code);
    await requireWorkshopSignIn(page);
    verifyWorkshopDatabases();
    // Reuse the provisioning session for handoffs, but exercise one returning sign-in in a clean context.
    // Keep the disposable session in the test processes, never on disk.
    process.env[composedState] = JSON.stringify(await page.context().storageState());
  } finally {
    await browser.close();
  }
  return () => {
    delete process.env[composedState];
  };
}
