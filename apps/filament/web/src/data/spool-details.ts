// A spool's own values (#123, custom spools): what it shows, the copied values they replace, and
// which are yours, as /api/filament/spools/{code}/details answers. Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import type { Drying, Measurement, Range } from "./catalog";
import { readChanged, send } from "./spool-changes";
import type { Spool } from "./spools";

/** A size a spool is, or one its filament is sold in; any part can be unknown. */
export type SpoolSize = {
  weight: number | null;
  diameter: number | null;
  refill: boolean | null;
  empty_spool_weight: number | null;
};

/** The values a spool has, as the service keeps them on it. */
export type Values = {
  brand: string;
  filament: {
    name: string;
    material: string;
    diameters: number[];
    density: number | null;
    nozzle: Range;
    bed: Range;
    chamber: Range;
    drying: Drying;
    datasheet: Measurement[];
  };
  color: { name: string; hex: string | null; hexes: string[]; transmission_distance: number | null };
  sizes: SpoolSize[];
  size: SpoolSize;
};

/** `custom` is a spool linked to no catalog color; `yours` the keys of the values changed on it. */
export type SpoolValues = { custom: boolean; values: Values; copy: Values; yours: string[] };

/** Changes by key, such as `filament.bed`; null goes back to the copied value. */
export type DetailChanges = Record<string, unknown>;

const detailsPath = (code: string) => `/api/filament/spools/${code}/details`;

export const getSpoolValues = (code: string, context: RequestContext) =>
  readChanged<SpoolValues>(detailsPath(code), context);

export const editDetails = (code: string, changes: DetailChanges) => send<Spool>("PATCH", detailsPath(code), changes);

/** Add a custom spool's link, or Add a spool's when it is filled from spool `like`. */
export const CUSTOM_SPOOL = "/filament/spools/new?custom";

export const likeHref = (code: string) => `/filament/spools/new?like=${code}`;
