import { defineConfig } from "vite";
import { elementApp } from "../../../shared/web/app.config.ts";
import manifest from "./manifest.json" with { type: "json" };

export default defineConfig(elementApp(import.meta.dirname, manifest));
