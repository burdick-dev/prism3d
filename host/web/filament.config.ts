import { resolve } from "node:path";
import { defineConfig } from "vite";
import { appearanceHead } from "./vite.appearance.ts";
import { releaseElements } from "./vite.release.ts";

// Release documents share artifacts from the independent Filament app build.
export default defineConfig({
  root: resolve(import.meta.dirname, "filament"),
  base: "/filament/",
  // The server prefixes the HTML entry points. Resolve lazy chunks and fonts relative to the
  // JS or CSS that loads them, so the same build works at any ingress path and on deep links.
  experimental: {
    renderBuiltUrl: (_, { hostType }) => ({ relative: hostType !== "html" }),
  },
  plugins: [appearanceHead(), releaseElements("/filament/assets/", "workshop")],
  build: {
    outDir: resolve(import.meta.dirname, "../../web/dist-filament"),
    emptyOutDir: true,
  },
  server: {
    port: 5174,
    // Use the local bundled service for API and login; cookies are origin-host scoped.
    proxy: {
      "/api": { target: "http://127.0.0.1:8080", ws: true },
      "/login/start": "http://127.0.0.1:8080",
      "/login/join": "http://127.0.0.1:8080",
      "/login/passkey": "http://127.0.0.1:8080",
      "/login/callback": "http://127.0.0.1:8080",
      "/logout": "http://127.0.0.1:8080",
      "/assets": "http://127.0.0.1:8080",
    },
  },
});
