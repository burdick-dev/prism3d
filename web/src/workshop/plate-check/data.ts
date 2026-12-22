import { useMutation, useQuery } from "@tanstack/react-query";
import { loginPath } from "../../sign-in/flow";
import { workshopClient } from "../data/query";
import { notices } from "../data/requests";

export type Point = [number, number];
export type Area = Point[];
export type Reference = { id: string; name: string; image: string };
export type Calibration = {
  name: string;
  revision: string;
  area: Area | null;
  references: Reference[];
  trigger: "review" | "preparation" | null;
  pre_print_enabled: boolean;
};
export type Preview = { image: string; token: string };
export type Result = {
  image: string;
  verdict: "change" | "match" | "lighting" | "alignment" | "proportions";
  reference_id: string | null;
  ratio: number | null;
  marks: number[];
};

export const maxReferences = 5;

export function hasCalibration(data: Calibration) {
  return data.area !== null && data.references.length > 0;
}

type Action =
  | { action: "preview" | "check" }
  | { action: "area"; area: Area }
  | { action: "add"; token: string; name: string; confirmed: true; area: Area }
  | { action: "remove"; id: string }
  | { action: "automatic"; enabled: boolean };

const saved: Partial<Record<Action["action"], string>> = {
  add: "Empty reference and detection area saved.",
  area: "Detection area saved. Take a new photo to add a reference.",
  remove: "Empty reference removed.",
  automatic: "Automatic plate check setting saved.",
};

/** What went wrong: `code` names it for a test, and `message` is what a person reads. */
type Problem = { code: string; message: string };

const problems: Record<number, Problem> = {
  401: { code: "signed_out", message: notices.signedOut },
  403: { code: "forbidden", message: "You don’t have access to plate check." },
  404: { code: "not_found", message: "Printer not found." },
  409: { code: "stale", message: "Calibration changed or the photo expired. Reload and take a new photo." },
  422: {
    code: "invalid",
    message:
      "Check the detection area and reference details. Use a well-lit photo with visible plate detail and try again.",
  },
  502: {
    code: "no_image",
    message:
      "No fresh image. Check the shared camera or snapshot connection and try again. Discovery-only and personal cameras cannot be used.",
  },
};

const automaticProblems: Record<number, Problem> = {
  409: {
    code: "automatic_stale",
    message: "Calibration changed. Reload before changing automatic plate checks.",
  },
  422: {
    code: "automatic_invalid",
    message:
      "Could not save automatic plate checks. Make sure this printer supports them and has a saved area and reference.",
  },
};
const unavailable: Problem = { code: "unavailable", message: "Plate check is unavailable. Try again." };

class PlateError extends Error {
  readonly code: string;

  constructor(
    readonly status: number,
    problem: Problem = problems[status] ?? unavailable,
  ) {
    super(problem.message);
    this.code = problem.code;
  }
}

export function failure(error: Error): Problem {
  return error instanceof PlateError
    ? { code: error.code, message: error.message }
    : { code: "unreachable", message: "Could not reach plate check. Check your connection and try again." };
}

const key = (printerId: string) => ["plate-check", printerId] as const;

async function request<T>(printerId: string, init: RequestInit, errors?: Record<number, Problem>): Promise<T> {
  const response = await fetch(`/api/printers/${encodeURIComponent(printerId)}/plate-check`, {
    ...init,
    cache: "no-store",
  });
  if (response.status === 401) window.location.assign(loginPath(window.location.pathname + window.location.search));
  if (!response.ok) throw new PlateError(response.status, errors?.[response.status]);
  return response.json();
}

function submitAction(printerId: string, revision: string, action: Action) {
  return request<Calibration | Preview | Result>(
    printerId,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ...action, revision }),
    },
    action.action === "automatic" ? automaticProblems : undefined,
  );
}

export function useCalibration(printerId: string) {
  return useQuery(
    {
      queryKey: key(printerId),
      queryFn: ({ signal }) => request<Calibration>(printerId, { signal }),
      // Pin the revision while editing. The server rejects a stale revision on every action.
      staleTime: Number.POSITIVE_INFINITY,
      gcTime: 0,
      networkMode: "always",
    },
    workshopClient,
  );
}

/** Only the last action owns a camera image. Starting any action drops its predecessor's result or token. */
export function usePlateAction(printerId: string, revision: string) {
  const mutation = useMutation(
    {
      gcTime: 0,
      networkMode: "always",
      retry: false,
      mutationFn: (action: Action) => submitAction(printerId, revision, action),
      onSuccess: (data) => {
        if ("revision" in data) workshopClient.setQueryData(key(printerId), data);
      },
    },
    workshopClient,
  );
  const { data, error, isPending, mutate, reset } = mutation;
  return {
    preview: data && "token" in data ? data : undefined,
    result: data && "verdict" in data ? data : undefined,
    saved: mutation.isSuccess ? saved[mutation.variables.action] : undefined,
    needsReload: error instanceof PlateError && [401, 403, 404, 409].includes(error.status),
    error,
    busy: isPending,
    submit: mutate,
    reset,
  };
}

export type PlateAction = ReturnType<typeof usePlateAction>;
