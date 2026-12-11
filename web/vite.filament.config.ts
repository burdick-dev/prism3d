import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The filament app is its own build (ADR 0008), served by the filament service at /filament. It
// shares the workshop's frame, tokens and parts from src/.
export default defineConfig({
  root: "filament",
  base: "/filament/",
  plugins: [react()],
  build: {
    outDir: "../dist-filament",
    emptyOutDir: true,
  },
  server: {
    port: 5174,
    proxy: {
      "/api": "http://127.0.0.1:8080",
    },
  },
});
