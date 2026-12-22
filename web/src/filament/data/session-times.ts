import type { Correction, Visit } from "./automatic-drying";

export type Draft = { started_at: string; ended_at: string | null; spools: Visit[] };

// Compare the service's microsecond timestamps without truncating the boundary between two visits.
// Keep the actual strings for submission: local time alone is ambiguous during a DST fold.
function instant(value: string) {
  const fraction = value.match(/\.(\d+)/)?.[1] ?? "";
  return Date.parse(value) * 1000 + Number(fraction.padEnd(6, "0").slice(3, 6));
}

export function whole(visit: Visit, draft: Draft) {
  return (
    instant(visit.started_at) === instant(draft.started_at) &&
    (visit.ended_at === draft.ended_at ||
      (!!visit.ended_at && !!draft.ended_at && instant(visit.ended_at) === instant(draft.ended_at)))
  );
}

/** Whole-session visits follow a correction. For an interrupted run, only open visits inherit its finish. */
export function changeBoundary(draft: Draft, key: "started_at" | "ended_at", value: string): Draft {
  const spools = draft.spools.map((visit) =>
    whole(visit, draft) || (key === "ended_at" && visit.ended_at === null) ? { ...visit, [key]: value } : visit,
  );
  return { ...draft, [key]: value, spools };
}

export function correction(draft: Draft): Correction | string {
  const { started_at, ended_at } = draft;
  if (!started_at || !ended_at || !(instant(ended_at) > instant(started_at)) || Date.parse(ended_at) > Date.now()) {
    return "Choose a finish after the start and not in the future.";
  }
  if (!draft.spools.length) return "Pick at least one spool.";
  const spools: Correction["spools"] = [];
  const last = new Map<string, number>();
  for (const visit of [...draft.spools].sort((a, b) => instant(a.started_at) - instant(b.started_at))) {
    const start = instant(visit.started_at);
    const end = visit.ended_at && instant(visit.ended_at);
    if (!visit.ended_at || !end || !(start >= instant(started_at) && start < end && end <= instant(ended_at))) {
      return "Keep each spool’s time within the session, with Out at after In from.";
    }
    if ((last.get(visit.code) ?? -Infinity) > start) return "The same spool’s times cannot overlap.";
    last.set(visit.code, end);
    spools.push({ code: visit.code, started_at: visit.started_at, ended_at: visit.ended_at });
  }
  return { started_at, ended_at, spools };
}
