import { spoolDialog } from "../spool-page/dialog";

/** Use the owning publication's dialog styles at either inventory entry point. */
export function dryingDialog(host: HTMLElement, options: Parameters<typeof spoolDialog>[0]) {
  const owner = host.closest("filament-place-detail, filament-places, filament-spool-detail");
  return spoolDialog({ ...options, scope: owner?.localName ?? "filament-spool-detail" });
}
