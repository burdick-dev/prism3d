import { runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { availableControls, type Control, type Printer } from "../../fleet-data/printers";
import { notices, type Outcome } from "../../fleet-data/requests";
import { type Action, bindingOf, printerActionAvailable, run } from "./actions";
import { IconTooltip, lightButton, powerButton, transportButtons } from "./buttons";
import { Confirmation, message, type Prompt } from "./confirm";
import { MotionPanel } from "./motion";
import { PowerController } from "./power";
import "./controls.css";

type Pending = { action: Action; prompt: Prompt | undefined };

class PrintersControls extends LitElement {
  static override properties = {
    printer: { attribute: false },
    operable: { type: Boolean },
  };

  declare printer: Printer | undefined;
  declare operable: boolean;

  private readonly power = new PowerController(this);
  private readonly confirm = new Confirmation(this);
  private readonly motion = new MotionPanel(this);
  private readonly transportTip = new IconTooltip(this);
  private readonly lightTip = new IconTooltip(this);
  private session: Session | null = null;
  private binding: string | undefined;
  private pending: Pending | undefined;
  private notice: string | null = null;
  private promptNotice: string | null = null;
  private moveNotice: string | null = null;

  constructor() {
    super();
    this.operable = false;
  }

  /** The card menu passes its persistent trigger, not the menu item it removes. */
  confirmRemove(returnFocus?: HTMLElement) {
    if (this.isConnected && this.printer && this.admin && this.operable) this.ask({ kind: "remove" }, returnFocus);
  }

  protected override createRenderRoot() {
    return this;
  }

  private get runtime() {
    return runtimeFor(this.ownerDocument);
  }

  private get admin() {
    return this.runtime.session?.access.role === "admin";
  }

  private get canOperate() {
    const access = this.runtime.session?.access;
    return this.operable && access !== undefined && access.role !== "guest";
  }

  override disconnectedCallback() {
    this.pending = undefined;
    this.binding = undefined;
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    const printer = this.printer;
    const binding = printer && bindingOf(printer);
    const runtime = printer ? this.runtime : undefined;
    this.power.use(runtime);
    const session = runtime?.session ?? null;
    if (binding !== this.binding || session !== this.session) {
      this.binding = binding;
      this.session = session;
      this.pending = undefined;
      this.notice = this.promptNotice = this.moveNotice = null;
      this.motion.reset();
      this.confirm.dismiss(false);
    }
    const prompt = this.confirm.prompt;
    if (printer && prompt && !this.validPrompt(prompt, printer)) this.confirm.dismiss();
  }

  protected override render() {
    const printer = this.printer;
    if (!printer) {
      this.lightTip.render();
      this.transportTip.render();
      return nothing;
    }
    const available = availableControls(printer);
    const busy = !!this.pending;
    const allowed = this.canOperate;
    const transport = allowed && available.stop ? (available.pause ? "pause" : "resume") : undefined;
    const disabled = !available.online || available.monitoring;
    const send = (control: Control) => void this.send({ kind: "control", control });
    const job = transportButtons(this.transportTip, transport, disabled || busy, send, (event) => {
      this.ask({ kind: "stop", job: jobOf(printer) }, openerOf(event));
    });
    const move = this.showMove(allowed ? available.motion : undefined, available.monitoring, busy);
    const devices = this.showDevices(printer, allowed && available.light, disabled, send);
    return html`
      ${row(job, move, devices)}
      ${allowed && available.monitoring ? html`<p class="printers-controls-monitoring">${notices.monitoringOnly}</p>` : nothing}
      ${message(this.notice)}
      ${this.confirm.render(printer, this.pending?.prompt === this.confirm.prompt && busy, this.promptNotice, () => this.submit())}
    `;
  }

  private showDevices(printer: Printer, showLight: boolean, disabled: boolean, send: (control: Control) => void) {
    const busy = !!this.pending;
    const pending = this.pending?.action;
    const light = lightButton(this.lightTip, showLight ? printer : undefined, disabled || busy, send);
    const outlet = powerButton(
      printer.name,
      this.power.forPrinter(printer.id),
      this.canOperate && this.admin,
      busy,
      pending?.kind === "power" ? pending.state : undefined,
      (event) => this.togglePlug(event),
    );
    return light !== nothing || outlet !== nothing
      ? html`<fieldset class="printers-controls-devices" aria-label="Device controls">${outlet} ${light}</fieldset>`
      : nothing;
  }

  private showMove(motion: ReturnType<typeof availableControls>["motion"], disabled: boolean, busy: boolean) {
    return this.motion.render(
      motion
        ? {
            motion,
            disabled,
            busy,
            notice: this.moveNotice,
            clearNotice: () => {
              this.moveNotice = null;
            },
            jog: (axis, distance) => void this.send({ kind: "jog", axis, distance }),
            home: () => void this.send({ kind: "home" }),
          }
        : undefined,
    );
  }

  private togglePlug(event: Event) {
    const printer = this.printer;
    if (!printer || !this.canOperate || !this.admin || this.pending || this.confirm.prompt) return;
    const target = this.power.forPrinter(printer.id)?.target;
    if (!target) return;
    if (target.state === "on") this.ask({ kind: "power", revision: target.revision }, openerOf(event));
    else void this.send({ kind: "power", state: "on", revision: target.revision });
  }

  private ask(prompt: Prompt, opener: HTMLElement | undefined) {
    const printer = this.printer;
    if (!printer || this.pending || this.confirm.prompt || !this.current(printer) || !this.validPrompt(prompt, printer))
      return;
    this.notice = this.promptNotice = null;
    const active = this.ownerDocument.activeElement;
    this.confirm.show(prompt, opener ?? (active instanceof HTMLElement ? active : undefined));
  }

  private submit() {
    const { printer } = this;
    const prompt = this.confirm.prompt;
    if (!printer || !prompt || !this.validPrompt(prompt, printer)) return;
    if (prompt.kind === "remove") void this.send({ kind: "remove" }, prompt);
    else if (prompt.kind === "stop") void this.send({ kind: "control", control: "stop" }, prompt);
    else void this.send({ kind: "power", state: "off", revision: prompt.revision }, prompt);
  }

  private validPrompt(prompt: Prompt, printer: Printer) {
    if (!this.canOperate) return false;
    if (prompt.kind === "remove") return this.admin;
    if (prompt.kind === "power") {
      const target = this.power.forPrinter(printer.id)?.target;
      return (
        this.admin &&
        (this.pending?.prompt === prompt || (target?.state === "on" && target.revision === prompt.revision))
      );
    }
    const { stop, online, monitoring } = availableControls(printer);
    return stop && online && !monitoring && prompt.job === jobOf(printer);
  }

  private available(action: Action, printer: Printer) {
    if (!this.canOperate) return false;
    if (action.kind === "remove") return this.admin;
    if (action.kind === "power") {
      const target = this.power.forPrinter(printer.id)?.target;
      return this.admin && target?.revision === action.revision && target.state !== action.state;
    }
    return printerActionAvailable(printer, action);
  }

  private current(printer: Printer) {
    return this.isConnected && this.binding === bindingOf(printer) && this.runtime.session === this.session;
  }

  private async send(action: Action, prompt?: Prompt) {
    const printer = this.printer;
    if (
      !printer ||
      this.pending ||
      this.confirm.prompt !== prompt ||
      !this.current(printer) ||
      !this.available(action, printer)
    )
      return;
    const ticket = { action, prompt };
    this.pending = ticket;
    this.notice = this.promptNotice = this.moveNotice = null;
    this.requestUpdate();
    const outcome = await run(this.runtime, printer, action);
    if (this.pending !== ticket || !this.printer || !this.current(this.printer)) return;
    this.pending = undefined;
    this.report(ticket, outcome);
    this.requestUpdate();
  }

  private report({ action, prompt }: Pending, outcome: Outcome) {
    if (prompt && this.confirm.prompt !== prompt) return;
    if (prompt && (outcome.ok || outcome.gone || prompt.kind === "power")) this.confirm.dismiss();
    if (outcome.ok) return;
    if (prompt && !outcome.gone && prompt.kind !== "power") this.promptNotice = outcome.notice;
    else if (action.kind === "jog" || action.kind === "home") this.moveNotice = outcome.notice;
    else this.notice = outcome.notice;
  }
}

function row(...parts: (ReturnType<typeof html> | typeof nothing)[]) {
  return parts.every((part) => part === nothing) ? nothing : html`<div class="printers-controls-row">${parts}</div>`;
}

function jobOf(printer: Printer) {
  return JSON.stringify([printer.job_started_at, printer.job_name]);
}

function openerOf(event: Event) {
  return event.currentTarget instanceof HTMLElement ? event.currentTarget : undefined;
}

export { PrintersControls as element };
