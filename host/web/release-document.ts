import { importsFor } from "../../shared/web/src/manifest.ts";

type InstalledApp = Parameters<typeof importsFor>[0][number];
type SharedModules = Parameters<typeof importsFor>[1];

export function releaseDocument(apps: readonly InstalledApp[], shared: SharedModules) {
  return {
    importMap: { imports: importsFor(apps, shared) },
    placements: {
      installed: apps.map(({ manifest: { id } }) => ({ id, apiBase: `/api/${id}/` })),
      elements: apps.flatMap(({ manifest, base }) =>
        manifest.elements.map(({ tag, module, stylesheet }) => ({
          owner: manifest.id,
          tag,
          module,
          stylesheet: `${base}${stylesheet}`,
        })),
      ),
    },
  };
}
