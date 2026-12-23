import type { Spool } from "./spools";

/** A session correction can remove automatic visits, unlike manual and AMS runs. */
function permanentRuns(spool: Spool) {
  const runs = (spool.drying ?? []).filter((run) => !run.automatic_session_id);
  return { count: runs.length, latest: Math.max(0, ...runs.map((run) => Date.parse(run.updated_at))) };
}

/** An answer overtaken by a later history or permanent drying correction must not replace it. */
export function newer(shown: Spool | null | undefined, answer: Spool | null) {
  if (!answer || shown?.code !== answer.code) return answer;
  const before = permanentRuns(shown);
  const next = permanentRuns(answer);
  const history = (answer.history?.length ?? 0) - (shown.history?.length ?? 0);
  const order = history || next.count - before.count || next.latest - before.latest;
  return order < 0 ? shown : answer;
}
