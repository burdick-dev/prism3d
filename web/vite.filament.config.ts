import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { filament, releaseElements } from "../host/web/vite.release.ts";
import { appearanceHead } from "./vite.appearance.ts";

// The filament app is its own build (ADR 0008), served by the filament service at /filament. It
// shares the workshop's frame, tokens and parts from src/.
export default defineConfig({
  root: "filament",
  base: "/filament/",
  // The server prefixes the HTML entry points. Resolve lazy chunks and fonts relative to the
  // JS or CSS that loads them, so the same build works at any ingress path and on deep links.
  experimental: {
    renderBuiltUrl: (_, { hostType }) => ({ relative: hostType !== "html" }),
  },
  plugins: [appearanceHead(), react(), releaseElements("/filament/assets/", [filament])],
  build: {
    outDir: "../dist-filament",
    emptyOutDir: true,
  },
  server: {
    port: 5174,
    // The API and sign-in are prism3d's, as in the workshop's dev server. Sign-in's page draws with
    // the workshop build's /assets. Cookies ignore the port, so a session made on either port works
    // on both.
    proxy: {
      "/api": { target: "http://127.0.0.1:8080", ws: true },
      "/login": "http://127.0.0.1:8080",
      "/logout": "http://127.0.0.1:8080",
      "/assets": "http://127.0.0.1:8080",
    },
  },
});
