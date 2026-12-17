import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { appearanceHead } from "./vite.appearance.ts";

export default defineConfig({
  plugins: [appearanceHead(), react()],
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
});
