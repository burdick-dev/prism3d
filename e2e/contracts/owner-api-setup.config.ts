import { chromium } from "@playwright/test";
import { setUpWorkshop, setupCode } from "../sign-in";
import { ownerApiOrigin } from "./settings";

// Optional bootstrap, only for a freshly started disposable Compose stack with the Sandbox issuer.
export default async function setUpOwnerApi() {
  const baseURL = ownerApiOrigin();
  if (!baseURL) return;
  const code = setupCode();
  const browser = await chromium.launch();
  try {
    await setUpWorkshop(await browser.newPage({ baseURL }), code);
  } finally {
    await browser.close();
  }
}
