import { resolve } from "node:path";
import { defineConfig, type ProxyOptions } from "vite";
import { appearanceHead } from "./vite.appearance.ts";
import { releaseElements } from "./vite.release.ts";

const workshop = { entry: "workshop", selection: "workshop", mount: "/" } as const;
const projects = { entry: "projects", selection: "workshop", mount: "/projects/" } as const;
const targets = {
  workshop,
  "printers-only": { ...workshop, selection: "printersOnly" },
  filament: { entry: "filament", selection: "workshop", mount: "/filament/" },
  projects,
  "projects-standalone": { ...projects, selection: "projects" },
} as const;

const backend = "http://127.0.0.1:8080";
const signIn = {
  "/login/start": backend,
  "/login/join": backend,
  "/login/passkey": backend,
  "/login/callback": backend,
  "/logout": backend,
};
const development = {
  workshop: { proxy: { ...signIn, "/api": { target: backend, ws: true } } },
  filament: { port: 5174, proxy: { ...signIn, "/api": { target: backend, ws: true }, "/assets": backend } },
  projects: { port: 5175, proxy: { "/api": backend, "/login": backend, "/logout": backend, "/assets": backend } },
} satisfies Record<string, { port?: number; proxy: Record<string, string | ProxyOptions> }>;

export default defineConfig(({ command, mode }) => {
  if (!Object.hasOwn(targets, mode)) throw new Error(`Unknown Prism3D release: ${mode}`);
  // The own-property check above narrows the CLI mode to a configured target.
  const { entry, selection, mount } = targets[mode as keyof typeof targets];
  return {
    root: resolve(import.meta.dirname, entry),
    // The Projects dev server owns the whole port; only its built assets have a prefix.
    base: command === "serve" && entry === "projects" ? "/" : mount,
    plugins: [appearanceHead(), releaseElements(`${mount}assets/`, selection)],
    // Filament's server prefixes the HTML. Lazy chunks and fonts resolve against their importer at ingress.
    ...(entry === "filament" && {
      experimental: { renderBuiltUrl: (_, { hostType }) => ({ relative: hostType !== "html" }) },
    }),
    build: {
      outDir: resolve(import.meta.dirname, "dist-release", mode),
      emptyOutDir: true,
    },
    server: development[entry],
  };
});
