import type { ReactiveController, ReactiveControllerHost } from "lit";

/** Timelapse workers do not publish a library notice. Let the runtime own the read and its cache. */
export class LibraryPoll implements ReactiveController {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private delay: number | undefined;

  constructor(
    host: ReactiveControllerHost,
    private readonly refresh: () => void,
  ) {
    host.addController(this);
  }

  use(delay?: number) {
    if (delay === this.delay) return;
    this.hostDisconnected();
    this.delay = delay;
    if (delay !== undefined) {
      this.timer = setInterval(this.refresh, delay);
    }
  }

  hostDisconnected() {
    clearInterval(this.timer);
    this.timer = undefined;
    this.delay = undefined;
  }
}
