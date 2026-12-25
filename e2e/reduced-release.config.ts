import { defineConfig } from "@playwright/test";
import { reducedSandbox } from "./composed-sandbox";

const { profile, baseURL } = reducedSandbox();

export default defineConfig({
  name: profile,
  testMatch: "reduced-release.ts",
  use: { baseURL, trace: "off" },
});
