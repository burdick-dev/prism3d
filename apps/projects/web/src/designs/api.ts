import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { projectsOwner } from "../screen/owner";
import { webUrl } from "../screen/web-url";
import { nonempty, record, validDesign } from "./decode";
import type { DesignId, DesignQueue, DesignRevision, DesignScope, DesignWrite } from "./model";

const path = "designs";
const scopeHeader = "X-Prism3D-Design-Scope";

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

async function request(context: RequestContext, query: string, options: RequestInit = {}) {
  try {
    const response = await context.request(path + query, { ...options, mode: "same-origin", redirect: "error" });
    if (!response.ok) throw new DesignError(response.status);
    if (response.status !== 200 && !(options.method === "POST" && response.status === 201)) throw new DesignError(0);
    const body: unknown = await response.json();
    if (!record(body)) throw new DesignError(0);
    return body;
  } catch (error) {
    context.signal.throwIfAborted();
    if (error instanceof DesignError) throw error;
    throw new DesignError(0);
  }
}

function confirmedString(value: unknown) {
  if (!nonempty(value)) throw new DesignError(0);
  return value;
}

interface Cursor {
  readonly after: string;
  readonly revision: DesignRevision;
  readonly scope: DesignScope;
}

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

async function page(context: RequestContext, cursor?: Cursor) {
  const query = cursor ? `?${new URLSearchParams({ after: cursor.after, revision: cursor.revision })}` : "";
  const body = await request(context, query, cursor ? { headers: { [scopeHeader]: cursor.scope } } : {});
  const version = pageVersion(body, cursor);
  const next = body["next"] === undefined ? undefined : confirmedString(body["next"]);
  return { ...version, items: pageItems(body["items"]), next };
}

async function read(context: RequestContext): Promise<DesignQueue> {
  if (context.session.access.role === "guest") throw new DesignError(401);
  const { scope, revision, items, next } = await page(context);
  const cursors = new Set<string>();
  let after = next;
  while (after) {
    if (cursors.has(after)) throw new DesignError(0);
    cursors.add(after);
    const more = await page(context, { after, revision, scope });
    items.push(...more.items);
    after = more.next;
  }
  if (new Set(items.map((item) => item.id)).size !== items.length) throw new DesignError(0);
  return { scope, revision, items };
}

export function designsResource(visit: string, check: number): Resource<DesignQueue> {
  return { owner: projectsOwner, key: [path, visit, check], staleTime: 0, read };
}

interface WriteInput {
  readonly queue: Pick<DesignQueue, "scope" | "revision">;
  readonly change: DesignWrite;
}

export type WriteOutcome =
  | { readonly status: "saved"; readonly id: DesignId }
  | { readonly status: "refused"; readonly error: DesignError };

function send(context: RequestContext, method: "POST" | "PUT", scope: DesignScope, body: unknown) {
  if (!nonempty(scope)) throw new DesignError(412);
  return request(context, "", {
    method,
    headers: { [scopeHeader]: scope, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

function checkSource(value: string | null) {
  if (value !== null && (!nonempty(value) || !webUrl(value))) throw new DesignError(422);
}

async function write({ queue, change }: WriteInput, context: RequestContext): Promise<WriteOutcome> {
  try {
    if ("requestId" in change) {
      checkSource(change.details.source_url);
      const { id } = await send(context, "POST", queue.scope, {
        request_id: change.requestId,
        details: change.details,
        target: change.target,
      });
      return { status: "saved", id: confirmedString(id) };
    }
    if (change.action === "edit" && change.details.source_url !== undefined) checkSource(change.details.source_url);
    const { revision } = await send(context, "PUT", queue.scope, { revision: queue.revision, change });
    if (confirmedString(revision) === queue.revision) throw new DesignError(0);
    return { status: "saved", id: change.id };
  } catch (error) {
    if (error instanceof DesignError) return { status: "refused", error };
    throw error;
  }
}

export const designMutation: Mutation<WriteInput, WriteOutcome> = {
  owner: projectsOwner,
  // Queue revision is a precondition common to every design write.
  record: ({ queue }) => [path, queue.scope],
  write,
};
