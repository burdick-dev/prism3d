import { defineConfig, mergeConfig } from "vite";
import { workshopConfig } from "./vite.config.ts";

// Disposable #552 browser fixture. Use --outDir to put it in the sandbox.
export default defineConfig(
  mergeConfig(workshopConfig("printersOnly"), {
    build: { outDir: "../host/web/dist/printers-only", emptyOutDir: true },
  }),
);
