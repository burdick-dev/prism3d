import { CATALOG, MY_SPOOLS } from "./data/remembered-search";

const places = "/filament/places";
const colors = `${CATALOG}/colors`;
const exact = new Map([
  [MY_SPOOLS, "filament-my-spools"],
  [CATALOG, "filament-catalog"],
  [places, "filament-places"],
  ["/filament/spools/new", "filament-add-spool"],
  ["/filament/import", "filament-import"],
  ["/filament/invoice", "filament-invoice"],
  ["/filament/receive", "filament-receive"],
]);

export interface Route {
  readonly tag: string;
  readonly id?: string;
  readonly keepScroll?: boolean;
  readonly requiresMember?: boolean;
}

const keepScroll = new Set([MY_SPOOLS, CATALOG, places]);
const guarded = new Set(["filament-add-spool", "filament-import", "filament-invoice", "filament-receive"]);
const code = /^\/filament\/spools\/([A-HJKMNP-Z2-9]{5})$/i;
const place = /^\/filament\/places\/([A-HJKMNP-Z2-9]{3})$/i;
const scanned = /^\/filament\/s\/([A-HJKMNP-Z2-9]{5})$/i;

function idAfter(path: string, prefix: string) {
  if (!path.startsWith(`${prefix}/`)) return null;
  const tail = path.slice(prefix.length + 1);
  if (tail.includes("/")) return null;
  try {
    return decodeURIComponent(tail) || null;
  } catch {
    return null;
  }
}

export function scannedSpool(path: string) {
  return scanned.exec(path)?.[1]?.toUpperCase();
}

export function routeAt(path: string): Route | undefined {
  const tag = exact.get(path);
  if (tag) return { tag, keepScroll: keepScroll.has(path), requiresMember: guarded.has(tag) };
  const spool = code.exec(path)?.[1]?.toUpperCase();
  if (spool) return { id: spool, tag: "filament-spool-detail" };
  const location = place.exec(path)?.[1]?.toUpperCase();
  if (location) return { id: location, tag: "filament-place-detail" };
  const color = idAfter(path, colors);
  if (color) return { id: color, tag: "filament-color-detail" };
  const filament = idAfter(path, CATALOG);
  if (filament) return { id: filament, tag: "filament-filament-detail" };
  return undefined;
}
