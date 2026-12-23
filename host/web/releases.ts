import { readReleaseApp } from "./app-build.ts";

const applications = {
  printers: { surface: "/assets/" },
  filament: { surface: "/filament/assets/" },
  projects: { surface: "/projects/assets/" },
  production: { surface: "/assets/" },
  settings: { surface: "/assets/" },
} as const;

type App = keyof typeof applications;
export type AssetSurface = (typeof applications)[App]["surface"];

// Order is the approved sidebar order. These are release selections, not health checks.
export const releases = {
  workshop: ["printers", "filament", "projects", "settings"],
  withWorkflow: ["printers", "filament", "projects", "production", "settings"],
  withoutProjects: ["printers", "filament", "settings"],
  filament: ["filament", "settings"],
  projects: ["projects", "settings"],
  printersOnly: ["printers", "settings"],
} as const satisfies Record<string, readonly App[]>;

export function releaseApps(installed: readonly App[], hostSurface: AssetSurface = "/assets/") {
  return installed.map((id) => {
    const surface = id === "settings" ? hostSurface : applications[id].surface;
    const folder = `apps/${id}/`;
    return { ...readReleaseApp(id), surface, folder, base: `${surface}${folder}` };
  });
}
