import { html, LitElement, type ReactiveController } from "lit";
import { type EnginePort, height, type State, width } from "../../../../../../contract";
import "./viewport.css";

class ViewSignal implements ReactiveController {
  canvas: HTMLCanvasElement | undefined;
  state: State = { status: "loading" };
  #port: EnginePort | undefined;
  #release: (() => void) | undefined;

  constructor(private readonly host: Viewport) {
    host.addController(this);
  }

  hostConnected() {
    this.host.requestUpdate();
  }

  hostUpdate() {
    if (!this.host.isConnected || this.host.engine === this.#port) return;
    this.hostDisconnected();
    this.#port = this.host.engine;
    if (!this.#port) return;
    const canvas = this.host.ownerDocument.createElement("canvas");
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", "Wireframe cube");
    canvas.width = width;
    canvas.height = height;
    this.canvas = canvas;
    const unsubscribe = this.#port.subscribe((state) => {
      this.state = state;
      this.host.requestUpdate();
    });
    const detach = this.#port.attach(canvas);
    this.#release = () => {
      unsubscribe();
      detach();
    };
  }

  hostDisconnected() {
    this.#release?.();
    this.#release = undefined;
    this.#port = undefined;
    this.canvas = undefined;
    this.state = { status: "loading" };
  }
}

class Viewport extends LitElement {
  static override properties = { engine: { attribute: false } };
  declare engine: EnginePort | undefined;
  readonly #view = new ViewSignal(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { state, canvas } = this.#view;
    if (state.status === "failed")
      return html`<p role="alert" data-error="engine">Preview unavailable. Reload to retry.</p>`;
    return html`
      ${canvas}
      <output aria-label="Viewport state"
        data-state=${state.status}
        data-turn=${state.status === "ready" ? state.snapshot.turns : ""}
        data-busy=${state.status === "ready" && state.snapshot.busy}
      >${state.status === "ready" ? `Turns: ${state.snapshot.turns}` : "Opening preview"}</output>
    `;
  }
}

export { Viewport as element };
