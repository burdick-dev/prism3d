import type { Mutation, RequestContext } from "@prism3d/shared/runtime";
import { affected, filament } from "../data/changes";
import type { NewRun, Timing } from "../data/drying";
import { getPlaces } from "../data/places";
import { keys, resource } from "../data/query";
import { answer } from "../data/request";
import { getShelf } from "../data/spools";
import { spoolResource } from "../spool-resource";

export const placesResource = resource(keys.places, (context) => getPlaces(context));
export const shelfResource = resource(keys.shelf, (context) => getShelf(context));
export const historyResource = (code: string) => ({ ...spoolResource(code), reportRefreshing: true });

type Outcome = { ok: true } | { ok: false; code: "save_failed"; error: string };

async function write(method: string, path: string, body: Timing, context: RequestContext): Promise<Outcome> {
  const response = await answer(
    path,
    {
      method,
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify(body),
    },
    context,
  );
  if (response.ok) return { ok: true };
  const value: unknown = await response.json().catch(() => null);
  const error =
    [404, 409, 422].includes(response.status) &&
    value !== null &&
    typeof value === "object" &&
    "error" in value &&
    typeof value.error === "string" &&
    value.error;
  return { ok: false, code: "save_failed", error: error || "The change could not be saved. Try again." };
}

export const recordMutation: Mutation<NewRun, Outcome> = {
  owner: filament,
  record: () => ["drying"],
  write: (run, context) => write("POST", "/api/filament/drying", run, context),
  effects(answer, run, cache) {
    if (answer.ok) cache.invalidate(...affected("drying", run.spools));
  },
};

type Edit = { id: string; timing: Timing; spools: readonly { code: string }[] };

export const editMutation: Mutation<Edit, Outcome> = {
  owner: filament,
  record: ({ id }) => ["drying", id],
  write: ({ id, timing }, context) => write("PATCH", `/api/filament/drying/${encodeURIComponent(id)}`, timing, context),
  effects(answer, { spools }, cache) {
    if (answer.ok)
      cache.invalidate(
        ...affected(
          "drying",
          spools.map(({ code }) => code),
        ),
      );
  },
};
