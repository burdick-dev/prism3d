export const kinds = {
  source: "Source (CAD)",
  exchange: "Exchange (STEP, IGES)",
  mesh: "Mesh (STL, OBJ)",
  print: "Print (3MF)",
  sliced: "Sliced (G-code)",
  document: "Document",
  image: "Image",
  other: "Other",
};

export const captures = {
  manual: "Manual review",
  every: "Every settled edit",
  session: "After a quiet period",
  scheduled: "At a scheduled interval",
};

export const retentions = {
  all: "Keep all revisions",
  last: "Keep the last N revisions",
  days: "Keep the last N days",
  progressive: "Progressive",
};

export const displays = { individual: "Individual revisions", sessions: "Group by session" };

export type FileKind = keyof typeof kinds;
export interface Policy {
  readonly capture: keyof typeof captures;
  readonly minutes: number;
  readonly retention: keyof typeof retentions;
  readonly amount: number;
  readonly presentation: keyof typeof displays;
}

export type Target = { readonly scope: "workshop" } | { readonly scope: "location" | "project"; readonly id: string };
type Source = "default" | Target["scope"];
type Entry = { readonly source: Source; readonly policy: Policy };

export interface Snapshot {
  readonly revision: string;
  readonly policies: Readonly<Record<FileKind, Entry>>;
}

export const limits = { minutes: 1440, amount: 10000 };

export function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function isChoice<T extends object>(options: T, key: unknown): key is keyof T {
  return typeof key === "string" && Object.hasOwn(options, key);
}

export function validNumber(field: keyof typeof limits, value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= limits[field];
}

export function policyProblem(policy: Policy) {
  if (!validNumber("minutes", policy.minutes)) {
    return { code: "minutes_out_of_range", message: `Minutes must be a whole number from 1 to ${limits.minutes}.` };
  }
  if (!validNumber("amount", policy.amount)) {
    return { code: "amount_out_of_range", message: `Amount must be a whole number from 1 to ${limits.amount}.` };
  }
  return undefined;
}

function isPolicy(value: unknown): value is Policy {
  return (
    isRecord(value) &&
    isChoice(captures, value["capture"]) &&
    isChoice(retentions, value["retention"]) &&
    isChoice(displays, value["presentation"]) &&
    validNumber("minutes", value["minutes"]) &&
    validNumber("amount", value["amount"])
  );
}

const sources = new Set<unknown>(["default", "workshop", "location", "project"] satisfies Source[]);

function validEntry(value: unknown) {
  return isRecord(value) && sources.has(value["source"]) && isPolicy(value["policy"]);
}

export function isSnapshot(value: unknown): value is Snapshot {
  if (!isRecord(value)) return false;
  const { revision, policies } = value;
  return (
    typeof revision === "string" &&
    revision.length > 0 &&
    isRecord(policies) &&
    Object.keys(kinds).every((kind) => validEntry(policies[kind]))
  );
}
