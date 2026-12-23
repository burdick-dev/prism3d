import { availableControls, type Printer } from "../fleet-data/printers";

/** True only after the service accepts this command. */
export type SwitchLight = (printer: Printer, control: "light_on" | "light_off", leaving: boolean) => Promise<boolean>;

/** A manually watched camera releases only the light it successfully switched on. */
export class CameraLights {
  private readonly active = new Map<Printer["id"], (leaving: boolean) => void>();
  private readonly releasing = new Map<Printer["id"], Promise<void>>();

  constructor(private readonly switchLight: SwitchLight) {}

  turnOn(printer: Printer) {
    if (printer.light_on !== false || !availableControls(printer).automatic || this.active.has(printer.id)) return;
    // An old light-off must finish before a new visit sends light-on.
    const before = this.releasing.get(printer.id) ?? Promise.resolve();
    let closed = false;
    const accepted = before.then(() => !closed && this.switchLight(printer, "light_on", false)).catch(() => false);
    this.active.set(printer.id, (leaving) => {
      closed = true;
      const cleanup = accepted
        .then(async (ok) => {
          if (ok) await this.switchLight(printer, "light_off", leaving);
        })
        .catch(() => {
          // A release is best effort; a failed command must not block the next visit.
        });
      this.releasing.set(printer.id, cleanup);
      void cleanup.then(() => {
        if (this.releasing.get(printer.id) === cleanup) this.releasing.delete(printer.id);
      });
    });
  }

  release(id: Printer["id"], leaving = false) {
    const release = this.active.get(id);
    this.active.delete(id);
    release?.(leaving);
  }

  releaseAll(leaving = false) {
    for (const id of this.active.keys()) this.release(id, leaving);
  }
}
