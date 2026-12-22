import react from "@vitejs/plugin-react";
import { defineConfig, type UserConfig } from "vite";
import { filament, printers, releaseElements } from "../host/web/vite.release.ts";
import { appearanceHead } from "./vite.appearance.ts";

export function workshopConfig(apps: Parameters<typeof releaseElements>[1]): UserConfig {
  return {
    plugins: [appearanceHead(), react(), releaseElements("/assets/", apps)],
    server: {
      proxy: {
        "/api": { target: "http://127.0.0.1:8080", ws: true },
        "/login/start": "http://127.0.0.1:8080",
        "/login/join": "http://127.0.0.1:8080",
        "/login/passkey": "http://127.0.0.1:8080",
        "/login/callback": "http://127.0.0.1:8080",
        "/logout": "http://127.0.0.1:8080",
      },
    },
  };
}

export default defineConfig(workshopConfig([printers, filament]));
