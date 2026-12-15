// Assigning one of your spools to a printer slot whose filament has no RFID tag (#12, ADR 0019):
// the spools that are free to go there, and the move that puts one in the slot's place.

import { useEffect, useState } from "react";
import type { SlotPlace } from "./slot-spool";

/** One of your spools that is not in a printer, as the select lists it. */
export type Candidate = { code: string; name: string; grams: number; sameMaterial: boolean };

type Listed = {
  code: string;
  color: { name: string } | null;
  place: { kind: string } | null;
  remaining_grams: number;
};
type Group = { filament: { brand: string; name: string; material: string } | null; spools: Listed[] };

/** The first word of a material, so "PLA" and "PLA Matte" are alike and "PETG" is not "PLA". */
const family = (material: string | null | undefined) =>
  material
    ?.trim()
    .split(/[\s-]+/)[0]
    ?.toUpperCase() ?? "";

/** Spools not in a printer and not used up, those of the slot's material first. */
export function candidatesOf(groups: Group[], material: string | null): Candidate[] {
  const wanted = family(material);
  return groups
    .flatMap((group) =>
      group.spools
        .filter((spool) => spool.place?.kind !== "ams" && spool.place?.kind !== "external")
        .filter((spool) => spool.remaining_grams > 0)
        .map((spool) => ({
          code: spool.code,
          name: [group.filament?.brand, group.filament?.name, spool.color?.name].filter(Boolean).join(" ") || "Spool",
          grams: Math.round(spool.remaining_grams),
          sameMaterial: wanted !== "" && family(group.filament?.material) === wanted,
        })),
    )
    .sort((a, b) => Number(b.sameMaterial) - Number(a.sameMaterial));
}

/** Your spools that can go in the slot: null while reading, "unread" when they could not be. */
export type Candidates = Candidate[] | "unread" | null;

/** Your spools that can go in the slot, read when asked for; `retry` reads them again. */
export function useCandidates(material: string | null): { found: Candidates; retry: () => void } {
  const [found, setFound] = useState<Candidates>(null);
  const [tries, setTries] = useState(0);
  useEffect(() => {
    let current = true;
    setFound(null);
    fetch("/api/filament/spools", { credentials: "same-origin", headers: { Accept: "application/json" } })
      .then(async (response) => {
        if (!response.ok) throw new Error(String(response.status));
        const body = (await response.json()) as { groups: Group[] };
        if (current) setFound(candidatesOf(body.groups, material));
      })
      .catch(() => {
        if (current) setFound("unread");
      });
    return () => {
      current = false;
    };
  }, [material, tries]);
  return { found, retry: () => setTries((now) => now + 1) };
}

/** Puts the spool in the slot's place, and in its position when it is in an AMS. Null when done. */
export async function assignSpool(code: string, place: SlotPlace): Promise<string | null> {
  try {
    const response = await fetch(`/api/filament/spools/${encodeURIComponent(code)}/place`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify({ place_id: place.id, ...(place.position !== null ? { position: place.position } : {}) }),
    });
    if (response.ok) return null;
    const body = (await response.json().catch(() => null)) as { error?: string } | null;
    return body?.error ?? "The spool could not be assigned.";
  } catch {
    return "The spool could not be assigned.";
  }
}
