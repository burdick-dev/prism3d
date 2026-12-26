import { html, nothing } from "lit";

export const repository = "https://github.com/prism3d-app/prism3d";
export const filamentBrand = "Filament by Prism3D";

export interface Build {
  readonly version?: string | undefined;
  readonly revision?: string | undefined;
  readonly published?: boolean;
  readonly releaseTag?: string | undefined;
}

export const installedBuild: Build = {
  version: import.meta.env["VITE_PRISM3D_VERSION"],
  revision: import.meta.env["VITE_PRISM3D_BUILD"],
  published: import.meta.env["VITE_PRISM3D_PUBLISHED"] === "true",
  releaseTag: import.meta.env["VITE_PRISM3D_RELEASE_TAG"],
};

export function sidebarAbout(
  id: string,
  filament: boolean,
  build: Build,
  open: boolean,
  toggle: () => void,
  close: () => void,
) {
  const label = filament ? "About Filament" : "About Prism3D";
  function dismissOnEscape(event: KeyboardEvent) {
    if (!open || event.key !== "Escape") return;
    event.stopPropagation();
    close();
  }
  return html`
    <button class="sidebar-about-button" type="button" aria-expanded=${open} aria-controls=${id}
      @click=${toggle} @keydown=${dismissOnEscape}>
      <svg viewBox="0 0 20 20" aria-hidden="true" focusable="false">
        <circle cx="10" cy="10" r="8"></circle>
        <path d="M10 9v5m0-8h.01"></path>
      </svg>
      ${label}
    </button>
    <section id=${id} class="sidebar-about-panel" aria-label=${label} ?hidden=${!open} @keydown=${dismissOnEscape}>
      ${open ? aboutContents(filament ? filamentBrand : "Prism3D", build, close) : nothing}
    </section>`;
}

function aboutContents(brand: string, { version, revision, published, releaseTag }: Build, close: () => void) {
  const installed = [version && `Version ${version}`, revision && `Build ${revision}`].filter(Boolean).join(" · ");
  const releases = `${repository}/releases`;
  return html`
    <p class="sidebar-about-title">${brand}</p>
    ${installed ? html`<p class="sidebar-about-build">${installed}</p>` : nothing}
    ${published ? aboutLink("Release notes", releaseTag ? `${releases}/tag/${encodeURIComponent(releaseTag)}` : releases) : nothing}
    ${aboutLink("Report an issue", `${repository}/issues/new/choose`)}
    ${aboutLink("License", `${repository}/blob/main/LICENSE`, "AGPL-3.0-or-later")}
    <button type="button" @click=${close}>Close</button>`;
}

function aboutLink(label: string, href: string, detail?: string) {
  return html`
    <a href=${href} target="_blank" rel="noreferrer"
      aria-label=${`${[label, detail].filter(Boolean).join(", ")}, opens GitHub in a new tab`}>
      <span>${label}${detail ? html`<small>${detail}</small>` : nothing}</span>
      <svg viewBox="0 0 12 12" aria-hidden="true" focusable="false"><path d="M3 9 9 3M4 3h5v5"></path></svg>
    </a>`;
}
