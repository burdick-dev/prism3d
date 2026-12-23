import type { Mutation, RequestContext } from "@prism3d/shared/runtime";
import { refreshFilesKeys } from "../project-files/file-api";
import { newId } from "../screen/id";
import { errorMessage, isNonEmptyString, isNullableString, libraryResource, projectResource } from "../screen/library";
import { projectsOwner } from "../screen/owner";
import { upload } from "../screen/upload";
import type { Problem } from "./file-problems";
import type { InboxSource } from "./intake-api";
import { type ListingResult, listingPresentation } from "./listing";
import { confirmedMiss, groupProjectId, object, receipt } from "./receipt";
import type { BoundProject, reviewPlan } from "./review-plan";

export interface ImportAttempt {
  readonly id: string;
  readonly scope: string;
  readonly location: string;
  readonly record: readonly unknown[];
  readonly kind: "manual" | "group" | "revision";
  readonly transfer: (context: RequestContext) => Promise<Response>;
  readonly verify: (value: unknown) => string | undefined;
}

type GroupPlan = NonNullable<ReturnType<typeof reviewPlan>["plan"]>;
type Binding = BoundProject["binding"];
export interface RevisionStart {
  readonly location_id: string;
  readonly source: Binding & { revision_id: string };
  readonly destination: { type: "new"; title: string } | (Binding & { type: "new_model"; name: string });
}

export type ManualSource = { kind: "local"; file: File } | InboxSource;
export interface ManualFields {
  readonly title: string;
  readonly source_url: string;
  readonly creator: string;
  readonly license: string;
}

const uncertain = "Could not confirm the save. Check the receipt before starting another import.";
const fallback = "Check your selection and destination before saving.";

function encodePlan(plan: object) {
  const json = JSON.stringify(plan);
  if (new TextEncoder().encode(json).length > 64 * 1024) {
    throw new Error("Shorten the project name or credit details, or save fewer files together.");
  }
  return json;
}

function groupBody(plan: GroupPlan, id: string, files: ReadonlyMap<string, File>) {
  const body = new FormData();
  body.set("plan", encodePlan({ ...plan, import_id: id }));
  for (const entry of plan.entries) {
    if ("inbox" in entry) continue;
    const file = files.get(entry.id);
    if (!file) throw new Error("Choose the missing file again.");
    // All members reference the same original ZIP; only one bundle part.
    body.set("member" in entry ? "bundle" : entry.id, file);
  }
  return body;
}

export function groupAttempt(
  plan: GroupPlan,
  files: ReadonlyMap<string, File>,
  scope: string,
  location: string,
): ImportAttempt {
  const id = newId();
  const body = groupBody(plan, id, files);
  return {
    id,
    scope,
    location,
    kind: "group",
    record:
      plan.destination.type === "existing" ? projectResource(plan.destination.project_id).key : libraryResource().key,
    transfer: (context) => upload(context, "library/grouped", body, uncertain, scope),
    verify: (reply) => groupProjectId(reply, plan),
  };
}

export function revisionAttempt(selection: RevisionStart, scope: string, location: string): ImportAttempt {
  const id = newId();
  const body = encodePlan({ ...selection, import_id: id });
  const destination =
    selection.destination.type === "new"
      ? selection.destination
      : { type: "existing" as const, project_id: selection.destination.project_id };
  return {
    id,
    scope,
    location,
    kind: "revision",
    record: destination.type === "existing" ? projectResource(destination.project_id).key : libraryResource().key,
    transfer: (context) => upload(context, "library/from-revision", body, uncertain, scope),
    verify: (reply) => groupProjectId(reply, { destination, entries: [{ id, startsModel: true }] }),
  };
}

function manualBody(
  id: string,
  locationId: string,
  source: ManualSource,
  fields: ManualFields,
  listing?: ListingResult,
) {
  const body = new FormData();
  body.set("import_id", id);
  body.set("location_id", locationId);
  body.set("source_url", fields.source_url);
  if (source.kind === "local") body.set("file", source.file);
  else {
    body.set("inbox", source.inbox);
    body.set("inbox_file", source.file.name);
    body.set("inbox_version", source.file.version);
  }
  const display = listing && listingPresentation(listing);
  const optional = {
    title: fields.title,
    creator: fields.creator,
    license: fields.license,
    search_title: display?.title,
    search_snippet: display?.snippet,
    search_thumbnail_url: display?.thumbnail_url,
  };
  for (const [name, value] of Object.entries(optional)) if (value) body.set(name, value);
  return body;
}

function manualProjectId(value: unknown, listing: string, name: string) {
  if (!object(value)) return;
  const {
    id,
    source_url,
    file_name,
    creator,
    license,
    can_move,
    title,
    revision_id,
    location_id,
    location_name,
    location_revision,
  } = value;
  if (source_url !== listing || file_name !== name || typeof can_move !== "boolean") return;
  if (!isNullableString(creator) || !isNullableString(license)) return;
  if (![title, revision_id, location_id, location_name, location_revision].every(isNonEmptyString)) return;
  if (isNonEmptyString(id)) return id;
}

export function manualAttempt(
  source: ManualSource,
  fields: ManualFields,
  location: { id: string; name: string },
  scope: string,
  listing?: ListingResult,
): ImportAttempt {
  const id = newId();
  const body = manualBody(id, location.id, source, fields, listing);
  return {
    id,
    scope,
    kind: "manual",
    location: location.name,
    record: libraryResource().key,
    transfer: (context) => upload(context, "library", body, uncertain, scope),
    verify: (reply) => manualProjectId(reply, fields.source_url, source.file.name),
  };
}

export type WriteAction = "save" | "check" | "resend";
type WriteRequest = { attempt: ImportAttempt; action: WriteAction };
export type ImportOutcome =
  | { status: "saved"; project: string }
  | { status: "rejected"; problem: Problem }
  | { status: "uncertain"; next: "check" | "resend"; problem: Problem };

function notConfirmed(next: "check" | "resend", message: string): ImportOutcome {
  return { status: "uncertain", next, problem: { code: "unconfirmed", message } };
}

function replyJson(response: Response): Promise<unknown> {
  return response.json().catch(() => null);
}

async function check(context: RequestContext, attempt: ImportAttempt, reason = ""): Promise<ImportOutcome> {
  const response = await receipt(context, attempt.id, attempt.scope).catch(() => null);
  if (response?.status === 200) {
    const project = attempt.verify(await replyJson(response));
    if (project) return { status: "saved", project };
  }
  if (response && confirmedMiss(response, attempt.scope)) {
    return attempt.kind === "manual"
      ? transfer(context, { attempt, action: "resend" })
      : notConfirmed(
          "resend",
          [reason, "No receipt yet. Retry to send this same selection again."].filter(Boolean).join(" "),
        );
  }
  return notConfirmed("check", [reason, uncertain].filter(Boolean).join(" "));
}

function problem(reply: unknown, http: number, kind: ImportAttempt["kind"]): Problem {
  const data = object(reply) ? reply : {};
  const code = typeof data["code"] === "string" ? data["code"] : "rejected";
  const invalid = kind === "manual" && (http === 413 || (http === 422 && !data["error"]));
  return {
    code: http === 409 ? "destination_conflict" : invalid ? "invalid_file" : code,
    message: errorMessage(data["error"], fallback),
  };
}

function ambiguous(context: RequestContext, request: WriteRequest, reason: string): Promise<ImportOutcome> {
  const { attempt } = request;
  if (attempt.kind === "manual") return Promise.resolve(notConfirmed("check", reason || uncertain));
  return check(context, attempt, reason);
}

async function transfer(context: RequestContext, request: WriteRequest): Promise<ImportOutcome> {
  const { attempt, action } = request;
  const response = await attempt.transfer(context).catch(() => null);
  if (!response) return ambiguous(context, request, "");
  const reply = await replyJson(response);
  if (response.status === 200 || response.status === 201) {
    const project = attempt.verify(reply);
    return project ? { status: "saved", project } : ambiguous(context, request, "");
  }
  const failure = problem(reply, response.status, attempt.kind);
  if (![400, 401, 403, 404, 409, 412, 413, 422].includes(response.status))
    return ambiguous(context, request, failure.message);
  // A rejected replay does not establish that the original could not commit.
  if (action === "resend") return notConfirmed("check", `${failure.message} ${uncertain}`);
  return { status: "rejected", problem: failure };
}

// Release large bodies from the runtime's completed mutation cache. The owner
// retains them only while the attempt needs to be checked or explicitly retried.
export interface ImportWrite {
  request: WriteRequest | undefined;
}
export const writeImport: Mutation<ImportWrite, ImportOutcome> = {
  owner: projectsOwner,
  record: ({ request }) => request?.attempt.record ?? libraryResource().key,
  write({ request }, context) {
    if (!request) throw new Error("Missing import attempt");
    return request.action === "check" ? check(context, request.attempt) : transfer(context, request);
  },
  effects(outcome, _, cache) {
    if (outcome.status === "saved") cache.invalidate(...refreshFilesKeys(outcome.project));
  },
};
