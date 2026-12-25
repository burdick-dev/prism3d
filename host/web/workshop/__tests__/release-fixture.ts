import filament from "../../../../apps/filament/web/manifest.json";
import help from "../../../../apps/help/web/manifest.json";
import printers from "../../../../apps/printers/web/manifest.json";
import production from "../../../../apps/production/web/manifest.json";
import projects from "../../../../apps/projects/web/manifest.json";
import settings from "../../../../apps/settings/web/manifest.json";
import { moduleName } from "../../../../shared/web/src/manifest";
import { releaseManifestId } from "../../src/release-manifest";

export function releaseFixture(selection?: readonly string[]) {
  const apps = [printers, filament, projects, production, help, settings]
    .filter(({ id }) => !selection || selection.includes(id))
    .map(({ id, sidebar, settingsSections, elements }) => ({
      id,
      sidebar,
      settingsSections,
      apiBase: `/api/${id}/`,
      elements: elements.map(({ tag }) => ({ tag, module: moduleName(id, tag), stylesheet: "/lit-test.css" })),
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
