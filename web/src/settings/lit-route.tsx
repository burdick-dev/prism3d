import { useEffect, useRef, useState } from "react";
import { readReleaseManifest } from "../../../host/web/src/release-manifest";
import type { SettingsContext, SettingsRoute } from "../../../shared/web/src/settings";
import { useAccess } from "../access";
import { appHref } from "../app-path";
import { useFilamentCapabilities } from "../filament/host";
import { placePublished } from "../lit-slice/document";

function isSettingsRoute(node: HTMLElement): node is SettingsRoute {
  return node.localName === "settings-page" && "settingsContext" in node;
}

/** Legacy document adapter, not a second Settings implementation. */
export function LitSettings({ projectsOnly = false }: { readonly projectsOnly?: boolean }) {
  const access = useAccess();
  const { product, climate, invoiceAi } = useFilamentCapabilities();
  const [route, setRoute] = useState<SettingsRoute | null | undefined>();
  const outlet = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let active = true;
    void placePublished("settings", "settings-page").then(
      (node) => {
        if (active) setRoute(isSettingsRoute(node) ? node : null);
      },
      () => {
        if (active) setRoute(null);
      },
    );
    return () => {
      active = false;
    };
  }, []);
  useEffect(() => {
    const mount = outlet.current;
    if (!route || !mount) return;
    mount.append(route);
    return () => route.remove();
  }, [route]);
  useEffect(() => {
    if (!route) return;
    const context: SettingsContext = {
      session: { epoch: 0, access },
      installed: readReleaseManifest(document).apps,
      ingressPath: appHref("/").slice(0, -1),
      standaloneFilament: product === "filament",
      climate: climate && !projectsOnly,
      invoiceAi: invoiceAi && !projectsOnly,
    };
    route.settingsContext = context;
  }, [route, access, product, climate, invoiceAi, projectsOnly]);
  return (
    <div ref={outlet}>
      {route === undefined && <p role="status">Loading settings…</p>}
      {route === null && <p role="alert">Settings could not load. Reload the page to try again.</p>}
    </div>
  );
}
