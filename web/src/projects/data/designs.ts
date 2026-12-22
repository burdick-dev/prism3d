import { loginPath } from "../../sign-in/flow";
import { storedWebUrl, webUrl } from "./web-url";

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

const statuses = ["active", "set_aside", "completed"] as const;
export type LibraryTarget = { project_id: string; model_id?: string; revision_id?: string; snapshot_id?: string };
export type Design = {
  id: string;
  status: (typeof statuses)[number];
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

function validStoredSource(value: unknown) {
  return value === null || (nonempty(value) && storedWebUrl(value) !== null);
}

function validTextFields({ title, notes, printer_type, material, source_url }: Record<string, unknown>) {
  return (
    nonempty(title) &&
    [notes, printer_type, material].every((text) => text === null || typeof text === "string") &&
    validStoredSource(source_url)
  );
}

function knownOption(options: object, value: unknown) {
  return nonempty(value) && Object.hasOwn(options, value);
}

function validDetails(value: unknown): value is DesignDetails {
  return (
    record(value) &&
    validTextFields(value) &&
    knownOption(stages, value["stage"]) &&
    knownOption(priorities, value["priority"])
  );
}

function validLibraryTarget(value: Record<string, unknown>) {
  if (!nonempty(value["project_id"])) return false;
  const keys = Object.keys(value).filter((key) => key !== "project_id");
  return (
    keys.length <= 1 &&
    keys.every((key) => ["model_id", "revision_id", "snapshot_id"].includes(key) && nonempty(value[key]))
  );
}

function validTarget(value: unknown): value is Design["target"] {
  if (value === null) return true;
  if (!record(value)) return false;
  if (value["unavailable"] === true) return Object.keys(value).length === 1;
  return validLibraryTarget(value);
}

function validIdentity({ id, status }: Record<string, unknown>) {
  return nonempty(id) && statuses.some((candidate) => candidate === status);
}

function validDesign(value: unknown): value is Design {
  return record(value) && validIdentity(value) && validDetails(value["details"]) && validTarget(value["target"]);
}

function expectedSuccess(status: number, method?: string) {
  return status === 200 || (method === "POST" && status === 201);
}

function checkStatus({ status, ok }: Response, method?: string) {
  if (status === 401) window.location.assign(loginPath(window.location.pathname + window.location.search));
  if (!ok) throw new DesignError(status);
  if (!expectedSuccess(status, method)) throw new DesignError(0);
}

async function request(query: string, options: RequestInit) {
  try {
    const response = await fetch(path + query, {
      ...options,
      cache: "no-store",
      mode: "same-origin",
      redirect: "error",
    });
    checkStatus(response, options.method);
    const body: unknown = await response.json();
    if (!record(body)) throw new DesignError(0);
    return body;
  } catch (error) {
    if (error instanceof DesignError) throw error;
    throw new DesignError(0);
  }
}

function confirmedString(value: unknown) {
  if (!nonempty(value)) throw new DesignError(0);
  return value;
}

type Cursor = { after: string; revision: string; scope: string };

function pageVersion(body: Record<string, unknown>, cursor?: Cursor) {
  const scope = confirmedString(body["scope"]);
  const revision = confirmedString(body["revision"]);
  if (cursor) {
    if (scope !== cursor.scope) throw new DesignError(412);
    if (revision !== cursor.revision) throw new DesignError(409);
  }
  return { scope, revision };
}

function pageItems(items: unknown) {
  if (!Array.isArray(items) || items.length > 100 || !items.every(validDesign)) throw new DesignError(0);
  return items;
}

async function page(signal: AbortSignal, cursor?: Cursor) {
  const query = cursor ? `?${new URLSearchParams({ after: cursor.after, revision: cursor.revision })}` : "";
  const headers = cursor ? { [scopeHeader]: cursor.scope } : undefined;
  const body = await request(query, { signal, headers });
  const version = pageVersion(body, cursor);
  const next = body["next"] === undefined ? undefined : confirmedString(body["next"]);
  return { ...version, items: pageItems(body["items"]), next };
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

function checkSource(value: unknown) {
  if (value !== null && (!nonempty(value) || !webUrl(value))) throw new DesignError(422);
}

export async function createDesign(
  scope: string,
  requestId: string,
  details: DesignDetails,
  target?: LibraryTarget,
): Promise<string> {
  checkSource(details.source_url);
  const { id } = await write("POST", scope, { request_id: requestId, details, target });
  return confirmedString(id);
}

export async function changeDesign(queue: DesignQueue, change: DesignChange): Promise<void> {
  if (change.action === "edit" && change.details.source_url !== undefined) checkSource(change.details.source_url);
  const { revision } = await write("PUT", queue.scope, { revision: queue.revision, change });
  if (confirmedString(revision) === queue.revision) throw new DesignError(0);
}
