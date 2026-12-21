import { type ReactNode, useEffect, useRef } from "react";
import type { Check, Checks, LocalTarget, Passed, Printer } from "./api";

export type Reviewed = Map<Printer, Check | { status: "not_matched" }>;

export function reviewChecks(checks: Checks, target?: LocalTarget) {
  const reviewed: Reviewed = new Map();
  const passed: Passed[] = [];
  const links = new Set<string>();
  let ambiguous = false;
  for (const [printer, check] of checks) {
    if (check.status !== "passed") {
      reviewed.set(printer, check);
      continue;
    }
    const { proof, local } = check;
    if (target && (!local || local.id !== target.id)) {
      reviewed.set(printer, { status: "not_matched" });
      continue;
    }
    if (local) {
      if (links.has(local.id)) ambiguous = true;
      links.add(local.id);
    }
    reviewed.set(printer, check);
    const { id, organization_id, name } = printer;
    passed.push({ id, organization_id, name, proof, local });
  }
  return { reviewed, passed, ambiguous };
}

export function printerCount(count: number) {
  return `${count} printer${count === 1 ? "" : "s"}`;
}

// A step replaces the previous controls, including the one that held focus.
export function Step({ children }: { children: ReactNode }) {
  const text = useRef<HTMLParagraphElement>(null);
  useEffect(() => text.current?.focus(), []);
  return (
    <p ref={text} tabIndex={-1}>
      {children}
    </p>
  );
}
