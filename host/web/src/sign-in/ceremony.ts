import type { ReactiveController, ReactiveControllerHost } from "lit";
import { signInError } from "./flow";
import type { PasskeyResult } from "./passkey";

/** Each form keeps its own pending attempt and error; a second submit cannot start the same flow. */
export class Ceremony implements ReactiveController {
  private attempt: AbortController | null = null;
  error: string | null = null;

  constructor(private readonly host: ReactiveControllerHost) {
    host.addController(this);
  }

  get busy() {
    return this.attempt !== null;
  }

  hostDisconnected() {
    this.attempt?.abort();
    this.attempt = null;
    this.error = null;
  }

  async run(next: string, act: (signal: AbortSignal) => Promise<PasskeyResult>) {
    if (this.attempt) return;
    this.attempt = new AbortController();
    const { signal } = this.attempt;
    this.error = null;
    this.host.requestUpdate();
    const result = await act(signal).catch((): PasskeyResult => ({ kind: "refused", error: "unavailable" }));
    if (signal.aborted) return;
    if (result.kind === "signed-in") {
      // safeNext has already checked the path; anchoring it here fixes the origin.
      window.location.assign(`${window.location.origin}${next}`);
      return;
    }
    this.attempt = null;
    this.error = signInError(result.error) ? result.error : "unavailable";
    this.host.requestUpdate();
  }
}
