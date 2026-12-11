import { useEffect } from "react";
import { Shell } from "../shell";
import { Catalogue } from "./catalogue/catalogue";
import { navigate, useArrivalFocus, useArrivals, usePlace, useTopOn } from "./data/location";
import { FilamentPage } from "./filament-page/filament-page";
import { Link } from "./link";

export const CATALOGUE = "/filament/catalogue";

/** The filament app at /filament (ADR 0008): the catalogue and each filament's page. */
export function FilamentApp() {
  const { path, search } = usePlace();
  useArrivals(path);
  const root = path === "/filament";
  useEffect(() => {
    if (root) navigate(CATALOGUE + search, true);
  }, [root, search]);
  const id = filamentId(path);
  useTopOn(id ?? "");
  return (
    <Shell current="Filament">
      <div className="filament">
        {path === CATALOGUE ? <Catalogue search={search} /> : null}
        {id ? <FilamentPage key={id} id={id} /> : null}
        {path !== CATALOGUE && !id && !root ? <Lost /> : null}
      </div>
    </Shell>
  );
}

/** The filament id in a filament page's address, or null when the address is not one. */
function filamentId(path: string): string | null {
  if (!path.startsWith(`${CATALOGUE}/`)) return null;
  try {
    return decodeURIComponent(path.slice(CATALOGUE.length + 1)) || null;
  } catch {
    // A broken escape such as "%E0%A4" names no filament.
    return null;
  }
}

function Lost() {
  const heading = useArrivalFocus<HTMLHeadingElement>();
  return (
    <div className="empty">
      <h1 ref={heading} tabIndex={-1}>
        Page not found
      </h1>
      <p>There is nothing at this address.</p>
      <Link href={CATALOGUE}>Go to the catalogue</Link>
    </div>
  );
}
