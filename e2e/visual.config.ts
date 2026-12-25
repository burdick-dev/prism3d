import { defineConfig } from "@playwright/test";
import app from "./apps.config";
import { required } from "./required";

// Keep the scenarios and Chromium fixed. Only the isolated host and the app it serves change trees.
if (!app.webServer || Array.isArray(app.webServer)) throw new Error("Expected one isolated app host");
export default defineConfig({
  ...app,
  webServer: { ...app.webServer, cwd: required(process.env["PRISM3D_VISUAL_HOST"], "isolated host directory") },
  testMatch: "visual.capture.ts",
  workers: 1,
  use: {
    ...app.use,
    deviceScaleFactor: 1,
    locale: "en-US",
    timezoneId: "UTC",
    reducedMotion: "reduce",
  },
  projects: [
    { name: "desktop-light", use: { viewport: { width: 1066, height: 800 }, colorScheme: "light" } },
    { name: "phone-dark", use: { viewport: { width: 390, height: 800 }, colorScheme: "dark" } },
  ],
});
