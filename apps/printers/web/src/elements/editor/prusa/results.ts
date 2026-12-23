import type { Printer as LocalPrinter } from "../../../fleet-data/printers";
import type { Check, Checks, Enrollment, Passed, Printer } from "./api";

export type Target = Pick<LocalPrinter, "id" | "name">;
type Reviewed = Check | { status: "not_matched" };

export const outcomes: Record<Reviewed["status"], string> = {
  passed: "Passed",
  offline: "Failed · Offline",
  unavailable: "Failed · Unavailable through Prusa Connect",
  already_added: "Already added",
  not_matched: "Not a match",
};

export function matches(checks: Checks, target?: Target) {
  const reviewed = new Map<Printer, Reviewed>();
  const passed: Passed[] = [];
  const links = new Set<string>();
  let ambiguous = false;
  for (const [printer, check] of checks) {
    if (check.status !== "passed") {
      reviewed.set(printer, check);
      continue;
    }
    const { local, proof } = check;
    if (target && local?.id !== target.id) {
      reviewed.set(printer, { status: "not_matched" });
      continue;
    }
    reviewed.set(printer, check);
    if (local) {
      if (links.has(local.id)) ambiguous = true;
      links.add(local.id);
    }
    const { id, organization_id, name } = printer;
    passed.push({ id, organization_id, name, proof, ...(local && { local }) });
  }
  return { reviewed, passed, ambiguous };
}

export function draft({ id, organization_id, name, proof, local }: Passed): Enrollment {
  return { id, organization_id, name, proof, location: null, ...(local && { local_id: local.id }) };
}

export function count(length: number) {
  return `${length} printer${length === 1 ? "" : "s"}`;
}

export function wording(passed: Passed[]) {
  const links = passed.flatMap(({ local }) => (local ? [local.name] : []));
  if (!links.length) {
    const action = `Add ${count(passed.length)}`;
    return {
      action,
      prompt: `${action} to your Printers page?`,
      done: `${count(passed.length)} added for your profile.`,
      pending: "Adding…",
      linked: false,
    };
  }
  const standalone = passed.length - links.length;
  const action = standalone
    ? `Add ${count(standalone)} and link ${count(links.length)}`
    : links.length === 1
      ? `Link to ${links[0]}`
      : `Link ${count(links.length)}`;
  return {
    action,
    prompt: `${action}?`,
    done: "Prusa Connect changes saved for your profile.",
    pending: "Linking…",
    linked: true,
  };
}

export function skippedReason(status: Reviewed["status"]) {
  return status === "not_matched" || status === "already_added" ? outcomes[status] : "Check failed";
}
