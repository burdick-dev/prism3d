import { readAppBuild, readLegacyManifest } from "./app-build.ts";

const applications = {
  printers: { surface: "/assets/" },
  filament: { surface: "/filament/assets/" },
  projects: { surface: "/projects/assets/" },
  settings: { surface: "/assets/" },
} as const;

type App = keyof typeof applications;
export type AssetSurface = (typeof applications)[App]["surface"];

// Order is the approved sidebar order. These are release selections, not health checks.
export const releases = {
  workshop: ["printers", "filament", "projects", "settings"],
  filament: ["filament", "settings"],
  projects: ["projects", "settings"],
  printersOnly: ["printers", "settings"],
} as const satisfies Record<string, readonly App[]>;

export function releaseApps(installed: readonly App[]) {
  return installed.map((id) => {
    const { surface } = applications[id];
    const folder = `apps/${id}/`;
    const build =
      id === "printers" || id === "filament" ? readAppBuild(id) : { manifest: readLegacyManifest(id), artifacts: null };
    return { ...build, surface, folder, base: `${surface}${folder}` };
  });
}
