import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { releaseElements } from "../host/web/vite.release.ts";
import { appearanceHead } from "./vite.appearance.ts";

// Bundled Projects is a separate build, but uses the workshop's shell and sign-in.
export default defineConfig(({ command, mode }) => ({
  root: "projects",
  // The dev server owns its whole port. Only built assets need a shared prefix.
  base: command === "serve" ? "/" : "/projects/",
  plugins: [
    appearanceHead(),
    react(),
    releaseElements("/projects/assets/", mode === "standalone" ? "projects" : "workshop"),
  ],
  build: {
    outDir: "../dist-projects",
    emptyOutDir: true,
  },
  server: {
    port: 5175,
    proxy: {
      "/api": "http://127.0.0.1:8080",
      "/login": "http://127.0.0.1:8080",
      "/logout": "http://127.0.0.1:8080",
      "/assets": "http://127.0.0.1:8080",
    },
  },
}));
