import { publishedElement, type ReleaseManifest } from "../../host/web/src/release-manifest";
import { elementLoader } from "../../shared/web/src/element-loader";
import type * as Runtime from "../../shared/web/src/runtime";
import type { SettingsContext, SettingsRoute } from "../../shared/web/src/settings";

declare global {
  interface Window {
    contractHost: {
      mountSpool(code: string, view?: "weight"): Promise<void>;
      mountCard(printerId: string): Promise<void>;
    };
  }
}

const fixtureAccess: Runtime.Access = { role: "admin", profile: "contract-profile", version: 1 };

export async function prepareDocument(
  { installRuntime, readAccess }: typeof Runtime,
  manifest: ReleaseManifest,
  apiPrefix: string,
  upstream: boolean,
  settings: boolean,
) {
  const main = document.createElement("main");
  document.body.append(main);
  const load = elementLoader();
  const runtime = installRuntime(document, {
    installed: [{ id: "host", apiBase: "/api/" }, ...manifest.apps],
    ingressPath: apiPrefix,
    placeElement(owner, tag) {
      const publication = publishedElement(manifest, owner, tag);
      if (!publication) throw new Error(`Missing publication for ${owner}/${tag}`);
      return load(publication);
    },
  });
  const permission = upstream ? await readAccess(apiPrefix, new AbortController().signal) : { access: fixtureAccess };
  if (!("access" in permission)) throw new Error(`Cannot establish owner API session: ${permission.status}`);
  const session = { epoch: 1, access: permission.access };
  runtime.setSession(session);

  if (settings) {
    const context: SettingsContext = {
      session,
      installed: manifest.apps,
      ingressPath: apiPrefix,
      standaloneFilament: false,
      climate: false,
      invoiceAi: false,
    };
    const page = await runtime.place("settings", "settings-page");
    Object.assign(page, { settingsContext: context } satisfies Pick<SettingsRoute, "settingsContext">);
    main.append(page);
  }
  window.contractHost = {
    async mountSpool(code, view) {
      const spool = await runtime.place("filament", "filament-spool");
      spool.setAttribute("spool-code", code);
      if (view) spool.setAttribute("view", view);
      main.append(spool);
    },
    async mountCard(printerId) {
      const card = await runtime.place("printers", "printers-card");
      card.setAttribute("printer-id", printerId);
      main.append(card);
    },
  };
}
