import type { Claims } from "./file-api";
import type { previewIntake } from "./intake";
import { webUrl } from "./web-url";

type Group = NonNullable<ReturnType<typeof previewIntake>["plan"]> & { location_id: string };
type Credit = Partial<Record<keyof Claims, string | undefined>>;

function text(value?: string) {
  if (value === undefined) return true;
  return value.trim().length > 0 && !value.includes("\0") && new TextEncoder().encode(value).length <= 4096;
}

function address(value?: string) {
  return value === undefined || webUrl(value) !== null;
}

function validCredit(credit: Credit) {
  return Object.values(credit).every(text) && address(credit.source_url) && address(credit.license_url);
}

/** Attach optional credit to the selected entries without sending any files. */
export function creditPlan(group: Group | null, credits: ReadonlyMap<string, { attribution?: Credit }>) {
  const blocked: string[] = [];
  if (!group?.location_id) return { blocked, plan: null };
  const entries = group.entries.map((entry) => {
    const attribution = credits.get(entry.id)?.attribution;
    if (!attribution) return entry;
    if (!validCredit(attribution)) blocked.push(entry.id);
    return { ...entry, attribution };
  });
  const plan = blocked.length ? null : { ...group, entries };
  return { blocked, plan };
}
