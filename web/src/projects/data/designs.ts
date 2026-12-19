import { loginPath } from "../../sign-in/flow";
import { webUrl } from "./web-url";

const path = "/api/projects/designs";
const scopeHeader = "X-Prism3D-Design-Scope";

export const stages = {
  idea: "Idea",
  design: "Design",
  preparing: "Preparing",
  testing: "Testing",
  ready: "Ready",
} as const;
export const priorities = { low: "Low", normal: "Normal", high: "High" } as const;

export type DesignDetails = {
  title: string;
  notes: string | null;
  source_url: string | null;
  stage: keyof typeof stages;
  priority: keyof typeof priorities;
  printer_type: string | null;
  material: string | null;
};

type LibraryTarget = { project_id: string; model_id?: string; revision_id?: string; snapshot_id?: string };
export type Design = {
  id: string;
  status: "active" | "set_aside" | "completed";
  details: DesignDetails;
  target: null | { unavailable: true } | LibraryTarget;
};
export type DesignQueue = { scope: string; revision: string; items: Design[] };
export type DesignChange =
  | { action: "edit"; id: string; details: Partial<DesignDetails> }
  | { action: "link"; id: string; target: LibraryTarget | null }
  | { action: "move"; id: string; before: string | null }
  | { action: "set_aside" | "resume" | "complete" | "reopen" | "remove"; id: string };

const messages: Record<number, string> = {
  0: "Could not confirm the response. Reload My Designs before trying again.",
  401: "Sign in to use My Designs.",
  404: "The design or its Library link is no longer available. Reload My Designs to check it.",
  409: "My Designs changed. Reload the list before trying again.",
  412: "The signed-in profile changed. Reload My Designs for the current profile.",
  413: "The design is too large. Shorten the notes or source URL.",
  422: "Check the design details and use a web address without a username or password.",
};

export class DesignError extends Error {
  constructor(readonly status: number) {
    super(messages[status] ?? "My Designs is unavailable. Try again later.");
  }
}

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function nonempty(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function validSource(value: unknown) {
  return value === null || (nonempty(value) && webUrl(value) !== null);
}

function validDetails(value: unknown): value is DesignDetails {
  if (!record(value)) return false;
  const { title, notes, printer_type, material, source_url, stage, priority } = value;
  return (
    nonempty(title) &&
    [notes, printer_type, material].every((text) => text === null || typeof text === "string") &&
    validSource(source_url) &&
    nonempty(stage) &&
    Object.hasOwn(stages, stage) &&
    nonempty(priority) &&
    Object.hasOwn(priorities, priority)
  );
}

function validTarget(value: unknown): value is Design["target"] {
  if (value === null) return true;
  if (!record(value)) return false;
  if ("unavailable" in value) return value.unavailable === true && Object.keys(value).length === 1;
  if (!nonempty(value.project_id)) return false;
  const keys = Object.keys(value).filter((key) => key !== "project_id");
  return (
    keys.length <= 1 &&
    keys.every((key) => ["model_id", "revision_id", "snapshot_id"].includes(key) && nonempty(value[key]))
  );
}

function validDesign(value: unknown): value is Design {
  return (
    record(value) &&
    nonempty(value.id) &&
    (value.status === "active" || value.status === "set_aside" || value.status === "completed") &&
    validDetails(value.details) &&
    validTarget(value.target)
  );
}

async function request(query: string, options: RequestInit) {
  try {
    const response = await fetch(path + query, {
      ...options,
      cache: "no-store",
      mode: "same-origin",
      redirect: "error",
    });
    if (response.status === 401) window.location.assign(loginPath(window.location.pathname + window.location.search));
    if (!response.ok) throw new DesignError(response.status);
    if (response.status !== 200 && !(options.method === "POST" && response.status === 201)) throw new DesignError(0);
    const body: unknown = await response.json();
    if (!record(body)) throw new DesignError(0);
    return body;
  } catch (error) {
    if (error instanceof DesignError) throw error;
    throw new DesignError(0);
  }
}

type Cursor = { after: string; revision: string; scope: string };

async function page(signal: AbortSignal, cursor?: Cursor) {
  const query = cursor ? `?${new URLSearchParams({ after: cursor.after, revision: cursor.revision })}` : "";
  const headers = cursor ? { [scopeHeader]: cursor.scope } : undefined;
  const { scope, revision, items, next } = await request(query, { signal, headers });
  if (!nonempty(scope) || !nonempty(revision)) throw new DesignError(0);
  if (cursor && scope !== cursor.scope) throw new DesignError(412);
  if (cursor && revision !== cursor.revision) throw new DesignError(409);
  if (next !== undefined && !nonempty(next)) throw new DesignError(0);
  if (!Array.isArray(items) || items.length > 100 || !items.every(validDesign)) throw new DesignError(0);
  return { scope, revision, items, next };
}

export async function getDesigns(signal: AbortSignal): Promise<DesignQueue> {
  const { scope, revision, items, next } = await page(signal);
  const cursors = new Set<string>();
  let after = next;
  while (after) {
    if (cursors.has(after)) throw new DesignError(0);
    cursors.add(after);
    const more = await page(signal, { after, revision, scope });
    items.push(...more.items);
    after = more.next;
  }
  if (new Set(items.map((item) => item.id)).size !== items.length) throw new DesignError(0);
  return { scope, revision, items };
}

function write(method: "POST" | "PUT", scope: string, body: unknown) {
  if (!nonempty(scope)) throw new DesignError(412);
  return request("", {
    method,
    headers: { [scopeHeader]: scope, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

export async function createDesign(scope: string, requestId: string, details: DesignDetails): Promise<string> {
  if (!validSource(details.source_url)) throw new DesignError(422);
  const { id } = await write("POST", scope, { request_id: requestId, details });
  if (!nonempty(id)) throw new DesignError(0);
  return id;
}

export async function changeDesign(queue: DesignQueue, change: DesignChange): Promise<void> {
  if (change.action === "edit" && change.details.source_url !== undefined && !validSource(change.details.source_url)) {
    throw new DesignError(422);
  }
  const { revision } = await write("PUT", queue.scope, { revision: queue.revision, change });
  if (!nonempty(revision) || revision === queue.revision) throw new DesignError(0);
}
