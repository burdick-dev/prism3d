import { chromium } from "@playwright/test";
import { setUpWorkshop, setupCode } from "../sign-in";
import { ownerApiOrigin, sandboxOrigin } from "./settings";

// Optional bootstrap, only for a freshly started disposable Compose stack with the Sandbox issuer.
export default async function setUpOwnerApi() {
  const baseURL = ownerApiOrigin();
  const code = sandboxOrigin() ? setupCode() : process.env["PRISM3D_CONTRACT_SETUP_CODE"];
  if (!code) return;
  if (!baseURL) throw new Error("Owner API setup needs PRISM3D_CONTRACT_API_ORIGIN");
  const browser = await chromium.launch();
  try {
    await setUpWorkshop(await browser.newPage({ baseURL }), code);
  } finally {
    await browser.close();
  }
}
