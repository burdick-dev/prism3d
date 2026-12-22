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
    (visit.started_at === draft.started_at || instant(visit.started_at) === instant(draft.started_at)) &&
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

function sessionError(draft: Draft) {
  const { started_at, ended_at } = draft;
  if (!started_at || !ended_at || !(instant(ended_at) > instant(started_at)) || Date.parse(ended_at) > Date.now()) {
    return "Choose a finish after the start and not in the future.";
  }
  return undefined;
}

function overlaps(other: Visit, start: number, end: number) {
  return instant(other.started_at) < end && instant(other.ended_at ?? "") > start;
}

/** A changed boundary can invalidate several visits. Allow them to be repaired one at a time. */
export function visitError(draft: Draft, visit: Visit, index: number) {
  const invalid = sessionError(draft);
  if (invalid) return invalid;
  const start = instant(visit.started_at);
  const end = instant(visit.ended_at ?? "");
  if (!(start >= instant(draft.started_at) && start < end && end <= instant(draft.ended_at ?? ""))) {
    return "Keep each spool’s time within the session, with Out at after In from.";
  }
  const conflict = draft.spools.some(
    (other, i) => i !== index && other.code === visit.code && overlaps(other, start, end),
  );
  if (conflict) return "The same spool’s times cannot overlap.";
  return undefined;
}

export function correction(draft: Draft): Correction | string {
  const invalid = sessionError(draft);
  if (invalid || !draft.ended_at) return invalid ?? "Choose a finish time.";
  if (!draft.spools.length) return "Pick at least one spool.";
  const spools: Correction["spools"] = [];
  for (const [index, visit] of draft.spools.entries()) {
    const error = visitError(draft, visit, index);
    if (error || !visit.ended_at) return error ?? "Choose when the spool left the dryer.";
    spools.push({ code: visit.code, started_at: visit.started_at, ended_at: visit.ended_at });
  }
  return { started_at: draft.started_at, ended_at: draft.ended_at, spools };
}
