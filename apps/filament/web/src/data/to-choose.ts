// Spools whose filament is still to be chosen (ADR 0026): the catalog colors one likely is, and
// choosing its filament, which links it to a color and keeps the rest of it. Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import type { InvoiceColor } from "./invoice";
import { readChanged, send } from "./spool-changes";
import type { Spool } from "./spools";

/** What the seller called the spool, the catalog colors it likely is, and the catalog's credit. */
export type Choices = { name: string; candidates: InvoiceColor[]; attribution: string | null };

export const getChoices = (code: string, context: RequestContext) =>
  readChanged<Choices>(`/api/filament/spools/${code}/choices`, context);

/** Links spool `code` to catalog color `color`; nothing else of it changes. */
export const chooseFilament = (code: string, color: string) =>
  send<{ spools: Spool[] }>("POST", "/api/filament/spools/link", { color_id: color, spools: [code] });

/** "Bambu Lab PLA Basic · Jade White": a catalog color as a match lists it. */
export const choiceName = (color: InvoiceColor) =>
  [`${color.brand} ${color.filament}`, color.color].filter(Boolean).join(" · ");
