import { type KeyboardEvent, useId, useLayoutEffect, useRef, useState } from "react";
import "./sidebar-about.css";

export const prism3dRepository = "https://github.com/burdick-dev/prism3d";
export const filamentBrand = "Filament by Prism3D";

type Build = {
  version?: string | undefined;
  revision?: string | undefined;
  published?: boolean;
  releaseTag?: string | undefined;
};

const installedBuild: Build = {
  version: import.meta.env["VITE_PRISM3D_VERSION"],
  revision: import.meta.env["VITE_PRISM3D_BUILD"],
  published: import.meta.env["VITE_PRISM3D_PUBLISHED"] === "true",
  releaseTag: import.meta.env["VITE_PRISM3D_RELEASE_TAG"],
};

export function SidebarAbout({ build = installedBuild, filament = false }: { build?: Build; filament?: boolean }) {
  const label = filament ? "About Filament" : "About Prism3D";
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const id = useId();

  useLayoutEffect(() => {
    if (!open) return;
    // The card grows above the trigger and can push it outside the sidebar's scrollport.
    button.current?.focus({ preventScroll: true });
    button.current?.scrollIntoView({ block: "nearest" });
  }, [open]);

  function close() {
    setOpen(false);
    button.current?.focus();
  }

  function onEscape(event: KeyboardEvent) {
    if (!open || event.key !== "Escape") return;
    event.stopPropagation();
    close();
  }

  return (
    <>
      <button
        ref={button}
        className="sidebar-about-button"
        type="button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => (open ? close() : setOpen(true))}
        onKeyDown={onEscape}
      >
        <svg viewBox="0 0 20 20" aria-hidden="true" focusable="false">
          <circle cx="10" cy="10" r="8" />
          <path d="M10 9v5m0-8h.01" />
        </svg>
        {label}
      </button>
      <section id={id} className="sidebar-about-panel" aria-label={label} hidden={!open} onKeyDown={onEscape}>
        {open && <AboutContents brand={filament ? filamentBrand : "Prism3D"} build={build} close={close} />}
      </section>
    </>
  );
}

function AboutContents({ brand, build, close }: { brand: string; build: Build; close: () => void }) {
  const { version, revision, published, releaseTag } = build;
  const installed = [version && `Version ${version}`, revision && `Build ${revision}`].filter(Boolean).join(" · ");
  const releases = `${prism3dRepository}/releases`;
  return (
    <>
      <p className="sidebar-about-title">{brand}</p>
      {installed && <p className="sidebar-about-build">{installed}</p>}
      {published && (
        <AboutLink
          label="Release notes"
          href={releaseTag ? `${releases}/tag/${encodeURIComponent(releaseTag)}` : releases}
        />
      )}
      <AboutLink label="Report an issue" href={`${prism3dRepository}/issues/new/choose`} />
      <AboutLink label="License" detail="AGPL-3.0-or-later" href={`${prism3dRepository}/blob/main/LICENSE`} />
      <button type="button" onClick={close}>
        Close
      </button>
    </>
  );
}

function AboutLink({ label, href, detail }: { label: string; href: string; detail?: string }) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      aria-label={`${[label, detail].filter(Boolean).join(", ")}, opens GitHub in a new tab`}
    >
      <span>
        {label}
        {detail && <small>{detail}</small>}
      </span>
      <svg viewBox="0 0 12 12" aria-hidden="true" focusable="false">
        <path d="M3 9 9 3M4 3h5v5" />
      </svg>
    </a>
  );
}
