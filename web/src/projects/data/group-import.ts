import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef } from "react";
import { groupReceipt, recoverGroup } from "./import-receipt";
import type { creditPlan } from "./intake-credit";
import { errorMessage, libraryApi } from "./library-api";
import { newSaveId, upload } from "./upload";
import { refreshProjectFiles } from "./use-library";

export type GroupPlan = NonNullable<ReturnType<typeof creditPlan>["plan"]>;
type Attempt = { plan: GroupPlan & { import_id: string }; files: ReadonlyMap<string, File>; scope: string };
type Action = "save" | "check" | "resend";
type Request = { attempt: Attempt; action: Action };

const uncertain = "Could not confirm the save. Check the receipt before starting another import.";
// Receive and review each allow 120 seconds; storage allows up to four 180-second windows.
const groupTimeout = (120 + 120 + 4 * 180 + 30) * 1000;

function encodePlan(plan: Attempt["plan"]) {
  const json = JSON.stringify(plan);
  if (new TextEncoder().encode(json).length > 64 * 1024) {
    throw new Error("Shorten the project name or credit details, or save fewer files together.");
  }
  return json;
}

function prepare({ plan, files }: Attempt) {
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
  const body = prepare(attempt);
  const response = await upload(`${libraryApi}/grouped`, body, uncertain, attempt.scope, groupTimeout).catch(
    () => null,
  );
  if (!response) return check(attempt);
  if (![200, 201].includes(response.status)) return rejected(response, request);
  return groupReceipt(response, attempt.plan).catch(() => check(attempt));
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
  function submit(plan: GroupPlan, files: ReadonlyMap<string, File>, scope: string) {
    if (!scope || next || busy.current) return;
    start({ action: "save", attempt: { plan: { ...plan, import_id: newSaveId() }, files, scope } });
  }
  function retry() {
    if (next && save.variables) start({ action: next, attempt: save.variables.attempt });
  }
  return {
    submit,
    retry,
    retryLabel: next === "resend" ? "Retry import" : "Check receipt",
    pending: save.isPending,
    locked: save.isPending || !!next,
    error: save.error?.message,
  };
}
