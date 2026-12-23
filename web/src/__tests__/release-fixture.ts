import filament from "../../../apps/filament/web/manifest.json";
import printers from "../../../apps/printers/web/manifest.json";
import projects from "../../../apps/projects/web/manifest.json";
import settings from "../../../apps/settings/web/manifest.json";
import { type ReleaseApp, releaseManifestId } from "../../../host/web/src/release-manifest";

const publications: Readonly<Record<string, readonly ReleaseApp["elements"][number][]>> = {
  printers: [{ tag: "printers-card", module: "@prism3d/printers/card", stylesheet: "/lit-test.css" }],
  filament: [{ tag: "filament-spool", module: "@prism3d/filament/spool", stylesheet: "/lit-test.css" }],
};

export function releaseFixture(selection?: readonly string[]) {
  const apps = [printers, filament, projects, settings]
    .filter(({ id }) => !selection || selection.includes(id))
    .map(({ id, sidebar, settingsSections }) => ({
      id,
      sidebar,
      settingsSections,
      apiBase: `/api/${id}/`,
      elements: publications[id] ?? [],
    }));
  return { apps };
}

export function setReleaseFixture(selection?: readonly string[]) {
  const script = document.getElementById(releaseManifestId) ?? document.createElement("script");
  script.id = releaseManifestId;
  script.setAttribute("type", "application/json");
  script.textContent = JSON.stringify(releaseFixture(selection));
  if (!script.isConnected) document.head.append(script);
}
