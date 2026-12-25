import type { Resource } from "@prism3d/shared/runtime";
import { appHref } from "../../../../../shared/web/src/app-path";
import type { HelpIndexEntry, HelpPublication } from "../../../../../shared/web/src/help/publication";

export function helpHref(id: string, section?: string | null) {
  return appHref(`/help/${id.replace(".", "/")}${section ? `#${section}` : ""}`);
}

/** The release has already prefixed asset paths for Supervisor ingress. Never follow a redirect. */
export async function readAsset(path: string, signal: AbortSignal) {
  if (!path.startsWith("/") || new URL(path, location.origin).pathname !== path || path.startsWith("//")) {
    throw new Error("Expected a local Help asset");
  }
  const response = await fetch(path, { mode: "same-origin", redirect: "error", cache: "no-store", signal });
  if (!response.ok) throw new Error(`Help asset unavailable (${response.status})`);
  return response;
}

function matches(value: unknown, id: string | undefined): value is HelpIndexEntry {
  if (!value || typeof value !== "object") return false;
  const entry: Partial<Record<keyof HelpIndexEntry, unknown>> = value;
  return entry.id === id && typeof entry.title === "string" && !!entry.title.trim() && typeof entry.text === "string";
}

function validIndex(value: unknown, ids: readonly string[]): value is readonly HelpIndexEntry[] {
  return Array.isArray(value) && value.length === ids.length && value.every((item, i) => matches(item, ids[i]));
}

/** Like the stylesheet, the index is a built asset, not an owner API endpoint. */
export function helpIndex({ index, ids }: HelpPublication): Resource<readonly HelpIndexEntry[]> {
  return {
    owner: { id: "help" },
    key: ["index", index, ids],
    staleTime: Infinity,
    async read({ signal }) {
      const response = await readAsset(index, signal);
      const data: unknown = await response.json();
      if (!validIndex(data, ids)) throw new Error("Help index does not match its manifest");
      return data;
    },
  };
}
