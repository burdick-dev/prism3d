import type { BrowserRuntime, Resource } from "@prism3d/shared/runtime";
import { count, nonempty, nullableText, object } from "../../../project-files/file-api";
import { projectApi, projectResource } from "../../../screen/library";
import { json, projectsOwner, readProjectJson } from "../../../screen/owner";
import { saveTimeoutMs } from "../../../screen/upload";

interface Place {
  id: string;
  revision: string;
  name: string;
  available: boolean;
}

export interface Policy {
  id: string;
  revision: string;
  name: string;
  transition: {
    destination: Place;
    trigger: "age_ns" | "available_bytes_at_most";
    value: string;
  } | null;
}

interface Assignment {
  operation: string;
  policy_id: string;
  policy_revision: string;
}

interface Receipt {
  assignment: Assignment;
  policy_name: string | null;
  destination: Place | null;
  blocked_step: "selection" | "preview" | "copy" | "switch" | null;
  switched: boolean;
  stale: boolean;
}

export interface Status {
  location_revision: string;
  current: Place;
  policies: Policy[];
  assignment: Assignment | null;
  receipt: Receipt | null;
}

type Impact =
  | { kind: "stay" }
  | { kind: "would_move"; versions: number; charge_bytes: string }
  | { kind: "blocked"; location_id: string; reason: "capacity" | "unavailable" | "changed" | "unverified" };

export interface Assessment {
  current: Place;
  rule: Policy;
  latest_save: string;
  impact: Impact;
  review: string | null;
}

export interface Choice {
  location_revision: string;
  previous: string | null;
  policy_id: string;
  policy_revision: string;
}

export type Action =
  | { action: "preview"; choice: Choice }
  | { action: "approve"; choice: Choice; review: string }
  | { action: "withdraw"; operation: string };

type Outcome =
  | { kind: "review"; assessment: Assessment; choice: Choice }
  | { kind: "saved" | "changed" | "denied" | "unconfirmed" | "failed" };

function place(value: unknown): value is Place {
  return (
    object(value) &&
    nonempty(value["id"]) &&
    nonempty(value["name"]) &&
    nonempty(value["revision"]) &&
    typeof value["available"] === "boolean"
  );
}

// Keep bytes and nanoseconds exact, including above Number.MAX_SAFE_INTEGER.
function decimal(value: unknown) {
  return nonempty(value) && /^\d{1,20}$/.test(value);
}

function policy(value: unknown): value is Policy {
  if (!object(value) || !nonempty(value["id"]) || !nonempty(value["name"]) || !nonempty(value["revision"]))
    return false;
  const rule = value["transition"];
  return (
    rule === null ||
    (object(rule) &&
      place(rule["destination"]) &&
      decimal(rule["value"]) &&
      (rule["trigger"] === "age_ns" || rule["trigger"] === "available_bytes_at_most"))
  );
}

function assignment(value: unknown): value is Assignment {
  return (
    object(value) && nonempty(value["operation"]) && nonempty(value["policy_id"]) && nonempty(value["policy_revision"])
  );
}

function receipt(value: unknown): value is Receipt {
  if (!object(value) || !assignment(value["assignment"])) return false;
  const { destination, blocked_step, switched, stale } = value;
  return (
    nullableText(value["policy_name"]) &&
    (destination === null || place(destination)) &&
    typeof stale === "boolean" &&
    typeof switched === "boolean" &&
    (!switched || (destination !== null && blocked_step === null)) &&
    [null, "selection", "preview", "copy", "switch"].some((step) => step === blocked_step)
  );
}

function status(value: unknown): value is Status {
  return (
    object(value) &&
    nonempty(value["location_revision"]) &&
    place(value["current"]) &&
    Array.isArray(value["policies"]) &&
    value["policies"].every(policy) &&
    (value["assignment"] === null || assignment(value["assignment"])) &&
    (value["receipt"] === null || receipt(value["receipt"]))
  );
}

function assessment(value: unknown, choice: Choice): value is Assessment {
  if (!object(value)) return false;
  const { current, rule, impact, review, latest_save } = value;
  if (
    !place(current) ||
    !policy(rule) ||
    !object(impact) ||
    rule.id !== choice.policy_id ||
    rule.revision !== choice.policy_revision ||
    !nonempty(latest_save) ||
    !Number.isFinite(Date.parse(latest_save))
  )
    return false;
  const destination = rule.transition?.destination;
  if (impact["kind"] === "blocked")
    return (
      review === null &&
      nonempty(impact["location_id"]) &&
      (impact["location_id"] === current.id || impact["location_id"] === destination?.id) &&
      ["capacity", "unavailable", "changed", "unverified"].some((reason) => impact["reason"] === reason)
    );
  if (!nonempty(review) || !current.available || destination?.available === false) return false;
  return (
    impact["kind"] === "stay" ||
    (impact["kind"] === "would_move" &&
      !!destination &&
      count(impact["versions"]) &&
      impact["versions"] > 0 &&
      decimal(impact["charge_bytes"]))
  );
}

export function placementResource(id: string, visit: string): Resource<Status> {
  return {
    owner: projectsOwner,
    key: ["placement", id, visit],
    staleTime: 0,
    async read(context) {
      const data = await readProjectJson<unknown>(context, `${projectApi(id)}/placement`);
      if (!status(data)) throw new Error("Invalid placement status");
      return data;
    },
  };
}

export function submit(runtime: BrowserRuntime, id: string, action: Action, signal: AbortSignal) {
  return runtime.mutate<Action, Outcome>(
    {
      owner: projectsOwner,
      record: () => projectResource(id).key,
      async write(input, context) {
        const response = await context.request(`${projectApi(id)}/placement`, {
          ...json("POST", input),
          signal: AbortSignal.any([signal, AbortSignal.timeout(saveTimeoutMs)]),
          redirect: "error",
        });
        if ([401, 403, 404].includes(response.status)) return { kind: "denied" };
        if (response.status === 409) return { kind: "changed" };
        if (input.action !== "preview") return { kind: response.status === 204 ? "saved" : "unconfirmed" };
        const data: unknown = response.ok && (await response.json());
        return assessment(data, input.choice)
          ? { kind: "review", assessment: data, choice: input.choice }
          : { kind: "failed" };
      },
    },
    action,
  );
}
