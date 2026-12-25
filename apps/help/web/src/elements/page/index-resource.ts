import type { Resource } from "@prism3d/shared/runtime";
import type { HelpIndexEntry, HelpPublication } from "../../../../../../shared/web/src/help/publication";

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
      // The document has already prefixed this path for Supervisor ingress.
      if (!index.startsWith("/") || index.startsWith("//") || index.includes("\\")) {
        throw new Error("Expected a local Help index");
      }
      const response = await fetch(index, { mode: "same-origin", redirect: "error", cache: "no-store", signal });
      if (!response.ok) throw new Error(`Help index unavailable (${response.status})`);
      const data: unknown = await response.json();
      if (!validIndex(data, ids)) throw new Error("Help index does not match its manifest");
      return data;
    },
  };
}
