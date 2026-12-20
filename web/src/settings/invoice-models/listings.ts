import { useCallback, useEffect, useRef, useState } from "react";
import type { Result } from "../home-assistant/api";
import { type Model, readModels } from "./api";

/** A provider's model list: being read, read, or not read because the key was refused or it was not reached. */
export type Listing =
  | { state: "reading" }
  | { state: "listed"; models: Model[] }
  | { state: "failed"; refused: boolean };

function listing(result: Result<Model[]>): Listing {
  if (result.ok) return { state: "listed", models: result.data };
  return { state: "failed", refused: result.code === "key_refused" };
}

/** The model lists of the connections `ids`, read while `enabled`; each failed one can be read again. */
export function useListings(ids: string[], enabled = true) {
  const [listings, setListings] = useState<Record<string, Listing>>({});
  const live = useRef(new AbortController());
  const wanted = ids.join(" ");

  const read = useCallback((id: string, signal: AbortSignal) => {
    setListings((current) => ({ ...current, [id]: { state: "reading" } }));
    void readModels(id, signal).then((result) => {
      if (!signal.aborted) setListings((current) => ({ ...current, [id]: listing(result) }));
    });
  }, []);

  useEffect(() => {
    if (!enabled || !wanted) return;
    const controller = new AbortController();
    live.current = controller;
    for (const id of wanted.split(" ")) read(id, controller.signal);
    return () => controller.abort();
  }, [wanted, enabled, read]);

  return { listings, retry: (id: string) => read(id, live.current.signal) };
}

/** The listed model `id`, or null when the list was read and no longer has it; undefined while unknown. */
export function listed(listing: Listing | undefined, id: string): Model | null | undefined {
  if (listing?.state !== "listed") return undefined;
  return listing.models.find((model) => model.id === id) ?? null;
}
