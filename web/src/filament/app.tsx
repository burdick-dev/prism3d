import { type ReactNode, useEffect } from "react";
import { Shell } from "../shell";
import { ADD_SPOOL, AddSpool } from "./add-spool/add-spool";
import { Catalogue } from "./catalogue/catalogue";
import { navigate, useArrivalFocus, useArrivals, usePlace, useTopOn } from "./data/location";
import { FilamentPage } from "./filament-page/filament-page";
import { Link } from "./link";
import { MY_SPOOLS, MySpools } from "./my-spools/my-spools";
import { OnePlace } from "./places/one-place";
import { PLACES, Places } from "./places/places";
import { SpoolPage } from "./spool-page/spool-page";

export const CATALOGUE = "/filament/catalogue";

/** The filament app at /filament (ADR 0008): your spools, the catalogue, each filament's page and places. */
export function FilamentApp() {
  const { path, search } = usePlace();
  useArrivals(path);
  const root = path === "/filament";
  useEffect(() => {
    if (root) navigate(MY_SPOOLS + search, true);
  }, [root, search]);
  const page = pageAt(path, search);
  useTopOn(page.key);
  return (
    <Shell current="Filament">
      <div className="filament">{root ? null : page.view}</div>
    </Shell>
  );
}

/**
 * The page at `path`, and a key that changes when a page opened from a list does, so it starts at
 * its top. The lists keep an empty key, so Back returns to where the list was.
 */
function pageAt(path: string, search: string): { key: string; view: ReactNode } {
  if (path === MY_SPOOLS) return { key: "", view: <MySpools search={search} /> };
  if (path === ADD_SPOOL) return { key: path + search, view: <AddSpool search={search} /> };
  if (path === CATALOGUE) return { key: "", view: <Catalogue search={search} /> };
  if (path === PLACES) return { key: "", view: <Places /> };
  const place = placeId(path);
  if (place) return { key: path, view: <OnePlace key={place} id={place} search={search} /> };
  const number = spoolNumber(path);
  if (number !== null) return { key: path, view: <SpoolPage key={number} number={number} /> };
  const id = filamentId(path);
  if (id) return { key: path, view: <FilamentPage key={id} id={id} /> };
  return { key: path, view: <Lost /> };
}

/** The number in a spool page's address, such as /filament/spools/12. */
function spoolNumber(path: string): number | null {
  const match = /^\/filament\/spools\/(\d{1,15})$/.exec(path);
  return match ? Number(match[1]) : null;
}

/** The place id in a place's address, such as /filament/places/0f6c…. */
function placeId(path: string): string | null {
  const match = /^\/filament\/places\/([0-9a-f-]{36})$/i.exec(path);
  return match ? match[1] : null;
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
      <Link href={MY_SPOOLS}>Go to my spools</Link>
    </div>
  );
}
