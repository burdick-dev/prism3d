import { createContext, useContext, useEffect, useRef, useState } from "react";
import type { SpoolReading } from "../../../apps/filament/web/src/spool-resource";
import { placePublished } from "./document";

type SpoolElement = HTMLElement & { snapshot?: SpoolReading | undefined };
const ownSpool = () => placePublished("filament", "filament-spool");
export const CardSpoolPlacement = createContext(ownSpool);

type SpoolProps = {
  code: string;
  materialLabel?: string | undefined;
  snapshot?: SpoolReading | undefined;
};

function update({ code, materialLabel, snapshot }: SpoolProps, element: SpoolElement) {
  element.setAttribute("spool-code", code);
  if (snapshot) element.setAttribute("view", "weight");
  else element.removeAttribute("view");
  if (materialLabel) element.setAttribute("material-label", materialLabel);
  else element.removeAttribute("material-label");
  element.snapshot = snapshot;
}

/** #558 removes this React placement; production loading always uses the owning build's publication. */
export function LitSpool(props: SpoolProps) {
  const placeSpool = useContext(CardSpoolPlacement);
  const [element, setElement] = useState<SpoolElement>();
  const [failed, setFailed] = useState(false);
  const outlet = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let present = true;
    void placeSpool().then(
      (placed) => {
        if (present) setElement(placed);
      },
      () => {
        if (present) setFailed(true);
      },
    );
    return () => {
      present = false;
    };
  }, [placeSpool]);
  useEffect(() => {
    if (element) {
      update(props, element);
      if (element.parentElement !== outlet.current) outlet.current?.append(element);
    }
  }, [element, props]);
  if (failed) {
    return (
      <p role="alert" aria-label="Filament unavailable">
        Filament is unavailable. Reload to try again.
      </p>
    );
  }
  return (
    <div ref={outlet}>
      {element ? null : (
        <p role="status" aria-label="Loading spool">
          Looking for its spool…
        </p>
      )}
    </div>
  );
}
