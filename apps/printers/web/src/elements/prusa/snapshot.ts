import type { BrowserRuntime, Mutation } from "@prism3d/shared/runtime";
import { duration } from "../../fleet-data/card-text";
import { type PrusaTarget, postPrusaAction, prusaAction } from "../../fleet-data/prusa-fleet";

const REFUSALS = {
  access: "You no longer have access to this snapshot.",
  busy: "The Prusa connection changed or is busy. Try again shortly.",
  throttled: "Too many requests. Wait before trying again.",
  unavailable: "Snapshot unavailable. Try again later.",
};
type Refusal = keyof typeof REFUSALS;

interface Capture {
  readonly capturedAt: string;
  readonly age: number;
  readonly receivedAt: number;
}

type PhotoView =
  | { readonly state: "closed" | "loading" }
  | { readonly state: "ready"; readonly url: string; readonly capture: Capture }
  | { readonly state: "failed"; readonly code: Refusal; readonly message: string };

function failed(code: Refusal): PhotoView {
  return { state: "failed", code, message: REFUSALS[code] };
}

function refusal(status: number): Refusal {
  if (status === 401 || status === 403) return "access";
  if (status === 409) return "busy";
  if (status === 429) return "throttled";
  return "unavailable";
}

function captureDetails(headers: Headers): Capture | undefined {
  const capturedAt = headers.get("X-Prusa-Captured-At");
  const seconds = headers.get("X-Prusa-Age-Seconds");
  const age = Number(seconds);
  if (!capturedAt || !Number.isFinite(Date.parse(capturedAt))) return undefined;
  if (!seconds || !/^\d+$/.test(seconds) || !Number.isSafeInteger(age)) return undefined;
  return { capturedAt, age, receivedAt: Date.now() };
}

interface PhotoRequest {
  readonly target: PrusaTarget;
  readonly signal: AbortSignal;
  receive: ((image: Blob, capture: Capture) => void) | undefined;
}

// Query Core caches only the status, not pixels, capture metadata or an object URL.
const photoRequest: Mutation<PhotoRequest, number> = {
  owner: prusaAction.owner,
  record: ({ target }) => prusaAction.record({ target, action: "snapshot" }),
  async write({ target, signal, receive }, context) {
    signal.throwIfAborted();
    const response = await postPrusaAction({ target, action: "snapshot" }, context, signal);
    if (response.status !== 200) return response.status;
    const capture = captureDetails(response.headers);
    if (!capture) return 0;
    const blob = await response.blob();
    context.signal.throwIfAborted();
    signal.throwIfAborted();
    if (blob.type !== "image/jpeg" || !blob.size) return 0;
    receive?.(blob, capture);
    return 200;
  },
};

/** The birth of a photo's object URL is tied to one request, surface, and verified binding. */
export class PrivateSnapshot {
  private controller: AbortController | undefined;
  private timer: ReturnType<typeof setInterval> | undefined;
  private current: PhotoView = { state: "closed" };

  constructor(private readonly update: () => void) {}

  get view() {
    return this.current;
  }

  close() {
    this.discard({ state: "closed" });
  }

  imageFailed(url: string) {
    if (this.current.state === "ready" && this.current.url === url) this.discard(failed("unavailable"));
  }

  async request(
    runtime: BrowserRuntime,
    target: PrusaTarget,
    lease: AbortSignal,
    current: () => boolean,
    recheck: () => void,
  ) {
    if (this.current.state === "loading") return;
    this.discard({ state: "loading" });
    const controller = new AbortController();
    this.controller = controller;
    const signal = AbortSignal.any([controller.signal, lease, AbortSignal.timeout(30_000)]);
    const active = () => !controller.signal.aborted && !lease.aborted && current();
    const receive = (image: Blob, capture: Capture) => {
      if (!active()) return;
      this.current = { state: "ready", url: URL.createObjectURL(image), capture };
      this.timer = setInterval(this.update, 1_000);
      this.update();
    };
    const request: PhotoRequest = { target, signal, receive };
    try {
      const status = await runtime.mutate(photoRequest, request);
      if (!active() || status === 200) return;
      this.discard(failed(refusal(status)));
      // A refusal may mean an older binding or an account that's busy. Never retry the photo.
      if (status === 401 || status === 403 || status === 409) recheck();
    } catch {
      if (active()) this.discard(failed("unavailable"));
    } finally {
      // A mutation keeps its variables. Don't retain the surface through the delivery callback.
      request.receive = undefined;
    }
  }

  private discard(next: PhotoView) {
    this.controller?.abort();
    this.controller = undefined;
    clearInterval(this.timer);
    this.timer = undefined;
    if (this.current.state === "ready") URL.revokeObjectURL(this.current.url);
    this.current = next;
    this.update();
  }
}

/** Use the age provided by the service, not the difference between two clocks. */
export function captureAge({ age, receivedAt }: Capture, now: number) {
  const seconds = age + Math.max(0, Math.floor((now - receivedAt) / 1000));
  const minutes = Math.floor(seconds / 60);
  const text = minutes < 1 ? `${seconds}s` : minutes < 60 ? `${minutes}m` : duration(minutes * 60);
  return { text, stale: minutes >= 5 };
}
