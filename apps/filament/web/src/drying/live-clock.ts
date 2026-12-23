import type { ReactiveController, ReactiveControllerHost } from "lit";

/** Render elapsed time locally, without polling the server or accruing clock drift. */
export class LiveClock implements ReactiveController {
  private timer: ReturnType<typeof setInterval> | undefined;

  constructor(private readonly host: ReactiveControllerHost) {
    host.addController(this);
  }

  use(active: boolean) {
    if (!active) this.hostDisconnected();
    else this.timer ??= setInterval(() => this.host.requestUpdate(), 1000);
  }

  hostDisconnected() {
    clearInterval(this.timer);
    this.timer = undefined;
  }
}
