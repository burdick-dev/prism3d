import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef } from "react";
import { type GroupAttempt, groupReceipt, recoverGroup } from "./import-receipt";
import type { creditPlan } from "./intake-credit";
import { errorMessage, libraryApi } from "./library-api";
import { newSaveId, upload } from "./upload";
import { refreshProjectFiles } from "./use-library";

export type GroupPlan = NonNullable<ReturnType<typeof creditPlan>["plan"]>;
type Attempt = { plan: GroupAttempt; scope: string; transfer: () => Promise<Response> };
type Binding = { project_id: string; generation: number; location_revision: string };
export type RevisionStart = {
  location_id: string;
  source: Binding & { revision_id: string };
  destination: { type: "new"; title: string } | (Binding & { type: "new_model"; name: string });
};
type Action = "save" | "check" | "resend";
type Request = { attempt: Attempt; action: Action };

const uncertain = "Could not confirm the save. Check the receipt before starting another import.";
// Receive and review each allow 120 seconds; storage allows up to four 180-second windows.
const groupTimeout = (120 + 120 + 4 * 180 + 30) * 1000;

function encodePlan(plan: GroupAttempt) {
  const json = JSON.stringify(plan);
  if (new TextEncoder().encode(json).length > 64 * 1024) {
    throw new Error("Shorten the project name or credit details, or save fewer files together.");
  }
  return json;
}

function prepare(plan: GroupPlan & GroupAttempt, files: ReadonlyMap<string, File>) {
  const body = new FormData();
  body.set("plan", encodePlan(plan));
  for (const item of plan.entries) {
    if ("inbox" in item) continue;
    // All members reference the same original. `set` keeps a single bundle part.
    attach(body, "member" in item ? "bundle" : item.id, files.get(item.id));
  }
  return body;
}

function attach(body: FormData, part: string, file?: File) {
  if (!file) throw new Error("Choose the missing file again.");
  body.set(part, file);
}

class Unconfirmed extends Error {
  constructor(
    message: string,
    readonly next: "check" | "resend",
  ) {
    super(message);
  }
}

async function check({ plan, scope }: Attempt, reason = "") {
  const prefix = reason ? `${reason} ` : "";
  const receipt = await recoverGroup(plan, scope).catch(() => {
    throw new Unconfirmed(prefix + uncertain, "check");
  });
  if (!receipt) throw new Unconfirmed(`${prefix}No receipt yet. Retry to send this same selection again.`, "resend");
  return receipt;
}

async function rejected(response: Response, { attempt, action }: Request) {
  const reply = await response.json().catch(() => null);
  const reason = errorMessage(reply?.error, "");
  if (![400, 401, 403, 404, 409, 412, 413, 422].includes(response.status)) return check(attempt, reason);
  const message = reason || "Check your selection and destination before saving.";
  // A rejected resend cannot rule out a concurrent commit of the first request.
  if (action === "resend") throw new Unconfirmed(`${message} ${uncertain}`, "check");
  throw new Error(message);
}

async function send(request: Request) {
  const { attempt, action } = request;
  if (action === "check") return check(attempt);
  const response = await attempt.transfer().catch(() => null);
  if (!response) return check(attempt);
  if (![200, 201].includes(response.status)) return rejected(response, request);
  return groupReceipt(response, attempt.plan).catch(() => check(attempt));
}

function revisionAttempt(selection: RevisionStart, scope: string): Attempt {
  const import_id = newSaveId();
  const destination = selection.destination;
  const body = JSON.stringify({ ...selection, import_id });
  return {
    scope,
    plan: {
      import_id,
      entries: [{ id: import_id, startsModel: true }],
      destination: destination.type === "new" ? destination : { type: "existing", project_id: destination.project_id },
    },
    transfer: () => upload(`${libraryApi}/from-revision`, body, uncertain, scope),
  };
}

export function useGroupImport(onSaved: (projectId: string) => void) {
  const client = useQueryClient();
  const busy = useRef(false);
  const save = useMutation({
    mutationFn: send,
    networkMode: "always",
    retry: false,
    gcTime: 0,
    onSuccess: ({ project_id }) => {
      void refreshProjectFiles(client, project_id);
    },
    onSettled: () => {
      busy.current = false;
    },
  });
  const next = save.error instanceof Unconfirmed ? save.error.next : null;
  function start(request: Request) {
    if (busy.current) return;
    busy.current = true;
    save.mutate(request, { onSuccess: ({ project_id }) => onSaved(project_id) });
  }
  function submit(group: GroupPlan, files: ReadonlyMap<string, File>, scope: string) {
    if (!scope || next) return;
    const plan = { ...group, import_id: newSaveId() };
    const transfer = () => upload(`${libraryApi}/grouped`, prepare(plan, files), uncertain, scope, groupTimeout);
    start({ action: "save", attempt: { plan, scope, transfer } });
  }
  function copy(selection: RevisionStart, scope: string) {
    if (!scope || next) return;
    start({ action: "save", attempt: revisionAttempt(selection, scope) });
  }
  function retry() {
    if (next && save.variables) start({ action: next, attempt: save.variables.attempt });
  }
  return {
    submit,
    copy,
    retry,
    busy,
    reset: save.reset,
    canRetry: !!next,
    retryLabel: next === "resend" ? "Retry import" : "Check receipt",
    pending: save.isPending,
    locked: save.isPending || !!next,
    error: save.error?.message,
    code: save.error instanceof Unconfirmed ? "unconfirmed" : "rejected",
  };
}
