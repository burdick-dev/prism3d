import { runtimeFor } from "@prism3d/shared/runtime";

/** Media and navigation use the same validated prefix as the configured printer API. */
export function printerHref(page: Document, path: string) {
  const base = runtimeFor(page).apiBase("printers");
  const prefix = base?.endsWith("/api/printers/") ? base.slice(0, -"/api/printers/".length) : "";
  return `${prefix}${path}`;
}
