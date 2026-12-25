import { defineConfig } from "@playwright/test";
import workshop from "./playwright.config";

// Run alone in a fresh bundled sandbox, never alongside other tests' workshop data.
export default defineConfig(workshop, { testMatch: "site.capture.ts" });
