import { useEffect } from "react";
import { Shell } from "../shell";
import { Catalogue } from "./catalogue/catalogue";
import { navigate, usePlace, useTopOn } from "./data/location";
import { FilamentPage } from "./filament-page/filament-page";
import { Link } from "./link";

export const CATALOGUE = "/filament/catalogue";

/** The filament app at /filament (ADR 0008): the catalogue and each filament's page. */
export function FilamentApp() {
  const { path, search } = usePlace();
  const root = path === "/filament";
  useEffect(() => {
    if (root) navigate(CATALOGUE + search, true);
  }, [root, search]);
  const id = path.startsWith(`${CATALOGUE}/`) ? decodeURIComponent(path.slice(CATALOGUE.length + 1)) : null;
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

function Lost() {
  return (
    <div className="empty">
      <h1>Page not found</h1>
      <p>There is nothing at this address.</p>
      <Link href={CATALOGUE}>Go to the catalogue</Link>
    </div>
  );
}
