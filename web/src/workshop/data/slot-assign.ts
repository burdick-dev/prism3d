// Assigning one of your spools to a printer slot whose filament has no RFID tag (#12, ADR 0019):
// the spools that are free to go there, and the move that puts one in the slot's place.

import { useEffect, useState } from "react";
import { placementReviewHeaders, unreadPlacementReview } from "../../placement-review";
import { bestFirst, colorDistance, family, type Match } from "./slot-match";
import type { SlotPlace } from "./slot-spool";

/** One of your spools that is not in a printer, as the assign dialog lists it. */
export type Candidate = Match & {
  code: string;
  name: string;
  grams: number;
  material: string | null;
  hex: string | null;
};

type Listed = {
  code: string;
  color: { name: string; hex: string | null; hexes: string[] } | null;
  place: { kind: string } | null;
  remaining_grams: number;
};
type Group = { filament: { brand: string; name: string; material: string } | null; spools: Listed[] };

/** What a slot reports of its filament: its material and `#RRGGBB` color. */
export type Reported = { material: string | null; color: string | null };

/** Spools not in a printer and not used up, matches to what the slot reports first. */
export function candidatesOf(groups: Group[], slot: Reported): Candidate[] {
  const wanted = family(slot.material);
  return groups
    .flatMap((group) =>
      group.spools
        .filter((spool) => spool.place?.kind !== "ams" && spool.place?.kind !== "external")
        .filter((spool) => spool.remaining_grams > 0)
        .map((spool) => {
          const hex = spool.color?.hex ?? spool.color?.hexes[0] ?? null;
          const material = group.filament?.material ?? null;
          return {
            code: spool.code,
            name: [group.filament?.brand, group.filament?.name, spool.color?.name].filter(Boolean).join(" ") || "Spool",
            grams: Math.round(spool.remaining_grams),
            material,
            hex,
            sameMaterial: family(material) !== "" && (wanted === "" || family(material) === wanted),
            distance: colorDistance(hex, slot.color),
          };
        }),
    )
    .sort(bestFirst);
}

/** Your spools that can go in the slot: null while reading, "unread" when they could not be. */
export type Candidates = Candidate[] | "unread" | null;

/** Your spools that can go in the slot, read when asked for; `retry` reads them again. */
export function useCandidates(slot: Reported): { found: Candidates; retry: () => void } {
  const { material, color } = slot;
  const [found, setFound] = useState<Candidates>(null);
  const [tries, setTries] = useState(0);
  useEffect(() => {
    let current = true;
    setFound(null);
    fetch("/api/filament/spools", { credentials: "same-origin", headers: { Accept: "application/json" } })
      .then(async (response) => {
        if (!response.ok) throw new Error(String(response.status));
        const body = (await response.json()) as { groups: Group[] };
        if (current) setFound(candidatesOf(body.groups, { material, color }));
      })
      .catch(() => {
        if (current) setFound("unread");
      });
    return () => {
      current = false;
    };
  }, [material, color, tries]);
  return { found, retry: () => setTries((now) => now + 1) };
}

/** Puts the spool in the slot's place, and in its position when it is in an AMS. Null when done. */
export async function assignSpool(code: string, place: SlotPlace): Promise<string | null> {
  // The same route also accepts deliberate ordinary moves. Never send this assignment without its proof.
  if (!place.placementReview) return unreadPlacementReview;
  try {
    const response = await fetch(`/api/filament/spools/${encodeURIComponent(code)}/place`, {
      method: "PUT",
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        "Content-Type": "application/json",
        ...placementReviewHeaders(place.placementReview),
      },
      body: JSON.stringify({ place: place.code, ...(place.position !== null ? { position: place.position } : {}) }),
    });
    if (response.ok) return null;
    const body = (await response.json().catch(() => null)) as { error?: string } | null;
    return body?.error ?? "The spool could not be assigned.";
  } catch {
    return "The spool could not be assigned.";
  }
}
