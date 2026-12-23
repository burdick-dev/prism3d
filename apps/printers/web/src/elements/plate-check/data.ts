import type { DataOwner, Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { calibration, comparison, preview } from "./decode";
import type { Calibration, Command, Preview, PrinterId, Result } from "./model";

export interface Problem {
  readonly code: string;
  readonly message: string;
  readonly blocksEdits?: true;
}

export const signedOut: Problem = {
  code: "signed_out",
  message: "Your session ended. Sign in again to continue.",
  blocksEdits: true,
};
export const forbidden: Problem = {
  code: "forbidden",
  message: "You don’t have access to plate check.",
  blocksEdits: true,
};
const unavailable: Problem = { code: "unavailable", message: "Plate check is unavailable. Try again." };
const unreachable: Problem = {
  code: "unreachable",
  message: "Could not reach plate check. Check your connection and try again.",
};

const problems: Readonly<Partial<Record<number, Problem>>> = {
  401: signedOut,
  403: forbidden,
  404: { code: "not_found", message: "Printer not found.", blocksEdits: true },
  409: {
    code: "stale",
    message: "Calibration changed or the photo expired. Reload and take a new photo.",
    blocksEdits: true,
  },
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

const automaticProblems: Readonly<Partial<Record<number, Problem>>> = {
  409: {
    code: "automatic_stale",
    message: "Calibration changed. Reload before changing automatic plate checks.",
    blocksEdits: true,
  },
  422: {
    code: "automatic_invalid",
    message:
      "Could not save automatic plate checks. Make sure this printer supports them and has a saved area and reference.",
  },
};

class ReadFailure extends Error {
  constructor(readonly problem: Problem) {
    super(problem.message);
  }
}

export function failure(error: unknown) {
  return error instanceof ReadFailure ? error.problem : unreachable;
}

const owner: DataOwner = { id: "printers" };
const key = (id: PrinterId) => ["plate-check", id];
const path = (id: PrinterId) => `${encodeURIComponent(id)}/plate-check`;

export interface CalibrationAnswer {
  readonly data: Calibration;
  /** Even an unchanged reload supersedes a conflict with an expired photo token. */
  readonly receipt: symbol;
}

const answerFor = (data: Calibration): CalibrationAnswer => ({ data, receipt: Symbol() });

// Calibration has no change notice. Pin its revision until an explicit reload or an acknowledged write.
export function calibrationFor(id: PrinterId): Resource<CalibrationAnswer> {
  return {
    owner,
    key: key(id),
    staleTime: Number.POSITIVE_INFINITY,
    async read({ request, session }) {
      if (session.access.role !== "admin") throw new ReadFailure(forbidden);
      const response = await request(path(id));
      if (!response.ok) throw new ReadFailure(problems[response.status] ?? unavailable);
      const answer = calibration(await json(response));
      if (!answer) throw new ReadFailure(unavailable);
      return answerFor(answer);
    },
  };
}

async function json(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    // A successful HTTP status is not a usable plate photo or calibration.
    return undefined;
  }
}

export type ActionOutcome =
  | { readonly status: "preview"; readonly preview: Preview }
  | { readonly status: "comparison"; readonly result: Result }
  | { readonly status: "saved"; readonly data: Calibration; readonly action: "add" | "area" | "remove" | "automatic" }
  | { readonly status: "failed"; readonly problem: Problem }
  | { readonly status: "stopped" };

interface ActionInput {
  readonly id: PrinterId;
  readonly revision: Calibration["revision"];
  readonly command: Command;
  readonly signal: AbortSignal;
}

function actionAnswer(command: Command, value: unknown): ActionOutcome {
  if (command.action === "preview") {
    const photo = preview(value);
    if (photo) return { status: "preview", preview: photo };
  } else if (command.action === "check") {
    const result = comparison(value);
    if (result) return { status: "comparison", result };
  } else {
    const data = calibration(value);
    if (data) return { status: "saved", data, action: command.action };
  }
  return { status: "failed", problem: unavailable };
}

async function write({ id, revision, command, signal }: ActionInput, context: RequestContext): Promise<ActionOutcome> {
  if (signal.aborted) return { status: "stopped" };
  if (context.session.access.role !== "admin") return { status: "failed", problem: forbidden };
  try {
    const response = await context.request(path(id), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ...command, revision }),
    });
    if (!response.ok) {
      const specific = command.action === "automatic" ? automaticProblems[response.status] : undefined;
      return { status: "failed", problem: specific ?? problems[response.status] ?? unavailable };
    }
    return actionAnswer(command, await json(response));
  } catch {
    return { status: "failed", problem: unreachable };
  }
}

export const plateAction: Mutation<ActionInput, ActionOutcome> = {
  owner,
  record: ({ id }) => key(id),
  write,
  effects(outcome, { id }, cache) {
    if (outcome.status === "saved") cache.replace(calibrationFor(id), answerFor(outcome.data));
  },
};
