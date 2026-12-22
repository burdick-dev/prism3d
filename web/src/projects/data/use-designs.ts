import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import { useId } from "react";
import {
  changeDesign,
  createDesign,
  type DesignChange,
  type DesignDetails,
  DesignError,
  type DesignQueue,
  getDesigns,
  type LibraryTarget,
} from "./designs";
import { useRecheck } from "./use-recheck";

// Never reuse a previous visit's private work, including while a new read is pending.
export function useDesigns() {
  const visit = useId();
  const { hidden, check, recheck } = useRecheck();
  const query = useQuery({
    queryKey: ["designs", visit, check],
    queryFn: ({ signal }) => getDesigns(signal),
    // Preserve an unsaved form while checking, but never show it until the
    // new response confirms the same scope. A new key cancels earlier reads.
    placeholderData: keepPreviousData,
    gcTime: 0,
    networkMode: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  async function refresh(resetProfile = false) {
    if (resetProfile) recheck();
    else await query.refetch();
  }
  return { query, check, refresh, concealed: hidden || query.isPlaceholderData };
}

export type Refresh = ReturnType<typeof useDesigns>["refresh"];
type Save = { requestId: string; details: DesignDetails; target?: LibraryTarget };
type Write = Save | DesignChange;

function isStaleEdit(status: number, request: Write) {
  return status === 409 && "action" in request && request.action === "edit";
}

export function useDesignWrite(queue: DesignQueue, refresh: Refresh) {
  const write = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async (request: Write) => {
      if ("requestId" in request) return createDesign(queue.scope, request.requestId, request.details, request.target);
      await changeDesign(queue, request);
      return request.id;
    },
    onSuccess: async () => {
      await refresh();
    },
    onError: async (error, request) => {
      if (!(error instanceof DesignError)) return;
      if ([401, 412].includes(error.status)) await refresh(true);
      if (isStaleEdit(error.status, request)) await refresh();
    },
  });
  return write;
}

export type DesignWrite = ReturnType<typeof useDesignWrite>;

function isCreation(request: Write | undefined) {
  return request !== undefined && "requestId" in request;
}

// Preserve the entire unconfirmed creation (including its exact target) on retry.
export function pendingCreation({ variables, error }: DesignWrite) {
  if (error instanceof DesignError && [413, 422].includes(error.status)) return;
  if (isCreation(variables)) return variables;
  return undefined;
}
