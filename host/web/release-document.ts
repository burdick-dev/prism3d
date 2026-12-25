import { helpIndexFile } from "../../shared/web/src/help/publication.ts";
import { importsFor } from "../../shared/web/src/manifest.ts";
import type { ReleaseManifest } from "./src/release-manifest.ts";

type InstalledApp = Parameters<typeof importsFor>[0][number];
type SharedModules = Parameters<typeof importsFor>[1];

export function releaseDocument(apps: readonly InstalledApp[], shared: SharedModules) {
  return {
    importMap: { imports: importsFor(apps, shared) },
    manifest: {
      apps: apps.map(({ manifest: { id, sidebar, elements, settingsSections, help, settingsHelp }, base }) => ({
        id,
        apiBase: `/api/${id}/`,
        ...(help?.length && {
          help: {
            index: `${base}${helpIndexFile}`,
            ids: help,
            ...(settingsHelp && { settingsHelp }),
            label: id === "help" ? "General" : (sidebar[0]?.label ?? id),
          },
        }),
        sidebar,
        settingsSections,
        elements: elements.map(({ tag, module, stylesheet }) => ({ tag, module, stylesheet: `${base}${stylesheet}` })),
      })),
    } satisfies ReleaseManifest,
  };
}
