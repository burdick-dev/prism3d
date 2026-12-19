import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useId, useState } from "react";
import {
  changeDesign,
  createDesign,
  type DesignChange,
  type DesignDetails,
  DesignError,
  type DesignQueue,
  getDesigns,
} from "./designs";

// Never reuse a previous visit's private work, including while a new read is pending.
export function useDesigns() {
  const visit = useId();
  const [hidden, setHidden] = useState(document.hidden);
  const [check, setCheck] = useState(0);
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
  useEffect(() => {
    const hide = () => setHidden(true);
    function verify() {
      setHidden(document.hidden);
      if (!document.hidden) setCheck((value) => value + 1);
    }
    const restore = (event: PageTransitionEvent) => {
      if (event.persisted) verify();
    };
    document.addEventListener("visibilitychange", verify);
    window.addEventListener("pagehide", hide);
    window.addEventListener("pageshow", restore);
    window.addEventListener("focus", verify);
    return () => {
      document.removeEventListener("visibilitychange", verify);
      window.removeEventListener("pagehide", hide);
      window.removeEventListener("pageshow", restore);
      window.removeEventListener("focus", verify);
    };
  }, []);
  async function refresh(resetProfile = false) {
    if (resetProfile) setCheck((value) => value + 1);
    else await query.refetch();
  }
  return { query, check, refresh, concealed: hidden || query.isPlaceholderData };
}

export type Refresh = ReturnType<typeof useDesigns>["refresh"];
type Save = { requestId: string; details: DesignDetails };
type Write = Save | DesignChange;

function isStaleEdit(status: number, request: Write) {
  return status === 409 && "action" in request && request.action === "edit";
}

export function useDesignWrite(queue: DesignQueue, refresh: Refresh) {
  const write = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async (request: Write) => {
      if ("requestId" in request) return createDesign(queue.scope, request.requestId, request.details);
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
