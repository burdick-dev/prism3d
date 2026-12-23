import type { Checks, Enrollment, Passed } from "../../settings/prusa-api";
import type { Review } from "./enrollment";

export function mergeChecks(review: Review | undefined, checks: Checks | undefined) {
  if (!review || !checks) return review;
  return { ...review, checks: new Map([...(review.checks ?? []), ...checks]) };
}

export function passedChecks(checks: Checks) {
  const passed: Passed[] = [];
  const links = new Set<string>();
  let ambiguous = false;
  for (const [printer, check] of checks) {
    if (check.status !== "passed") continue;
    const { id, organization_id, name } = printer;
    const { proof, local } = check;
    if (local) {
      if (links.has(local.id)) ambiguous = true;
      links.add(local.id);
    }
    passed.push({ id, organization_id, name, proof, ...(local && { local }) });
  }
  return { passed, ambiguous };
}

export function draft({ id, organization_id, name, proof, local }: Passed): Enrollment {
  return { id, organization_id, name, proof, location: null, ...(local && { local_id: local.id }) };
}
