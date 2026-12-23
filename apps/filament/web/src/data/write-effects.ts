import type { ResourceKey, WriteEffects } from "@prism3d/shared/runtime";
import { spoolResource } from "../spool-resource";
import { affected } from "./changes";
import { keys } from "./keys";
import { placementRefusal } from "./placement-review";
import type { Spool } from "./spools";

const spoolCode = /^spools\/([A-HJKMNP-Z2-9]{5})(?:[/?]|$)/i;
const placeCode = /^places\/([A-HJKMNP-Z2-9]{3})(?:[/?]|$)/i;
let transient = 0;

function isPreview(path: string) {
  return path.startsWith("import/preview") || path.startsWith("invoices/review") || path.startsWith("ai/invoices/read");
}

export function recordKey(path: string, method: string): ResourceKey {
  if (isPreview(path) || method === "GET") return ["request", path, ++transient];
  const code = spoolCode.exec(path)?.[1];
  if (code) return keys.spool(code.toUpperCase());
  const place = placeCode.exec(path)?.[1];
  if (place) return keys.place(place.toUpperCase());
  const dryer = /^automatic-drying\/([^/?]+)/.exec(path)?.[1];
  return dryer ? keys.dryer(dryer) : [path.split(/[/?]/, 1)[0]];
}

/** Only complete spool answers may replace the shared detail record. */
function spool(value: unknown): Spool | undefined {
  if (
    value === null ||
    typeof value !== "object" ||
    !("code" in value) ||
    typeof value.code !== "string" ||
    !("history" in value) ||
    !Array.isArray(value.history) ||
    !("drying" in value) ||
    !Array.isArray(value.drying)
  )
    return undefined;
  return value as Spool;
}

async function changedSpools(path: string, method: string, response: Response) {
  if (path === "spools/link") {
    const answer: { spools?: unknown[] } | null = await response
      .clone()
      .json()
      .catch(() => null);
    return answer?.spools?.flatMap((item) => spool(item) ?? []) ?? [];
  }
  if (!spoolCode.test(path) || (method === "DELETE" && !path.includes("/removed") && !path.includes("/tags/"))) {
    return [];
  }
  const answer = spool(
    await response
      .clone()
      .json()
      .catch(() => null),
  );
  return answer ? [answer] : [];
}

/** Mutations are the only local source of invalidation; SSE covers other writers. */
export async function publishWrite(path: string, method: string, response: Response) {
  if (!response.ok) return refusedEffects(response);
  if (method === "GET" || isPreview(path)) return undefined;
  return acceptedEffects(path, method, response);
}

async function refusedEffects(response: Response) {
  if (response.status !== 409) return undefined;
  const body: unknown = await response
    .clone()
    .json()
    .catch(() => null);
  if (placementRefusal(response.status, body)) {
    // Only refresh reads for the next review; never replace a draft's proof or repeat its write.
    return (cache: WriteEffects) => cache.invalidate(...affected("places", null));
  }
  return undefined;
}

async function acceptedEffects(path: string, method: string, response: Response) {
  if (path.startsWith("reusable-spools")) return (cache: WriteEffects) => cache.invalidate(keys.reusableSpools);
  if (path.startsWith("places")) {
    return (cache: WriteEffects) => cache.invalidate(...affected("places", null), keys.catalog, keys.onOrder);
  }
  if (path.startsWith("drying") || path.startsWith("automatic-drying")) {
    return (cache: WriteEffects) => cache.invalidate(...affected("drying", null));
  }
  return path.startsWith("spools") || path === "import" ? spoolEffects(path, method, response) : undefined;
}

async function spoolEffects(path: string, method: string, response: Response) {
  const spools = await changedSpools(path, method, response);
  const code = spoolCode.exec(path)?.[1];
  return (cache: WriteEffects) => {
    cache.invalidate(...affected("spools", code ? [code.toUpperCase()] : null));
    if (path === "import") cache.invalidate(keys.reusableSpools);
    for (const answer of spools) cache.replace(spoolResource(answer.code), answer);
  };
}
