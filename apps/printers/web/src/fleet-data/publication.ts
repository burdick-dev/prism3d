import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, noChange, nothing } from "lit";
import { AsyncDirective, directive, type PartInfo, PartType } from "lit/async-directive.js";

type PlacementProperties = {
  readonly attributes?: Readonly<Record<string, string | boolean | undefined>>;
  readonly properties?: Readonly<Record<string, unknown>>;
  readonly attached?: (element: HTMLElement) => void;
};

function configure(node: HTMLElement, inputs: PlacementProperties) {
  for (const [name, value] of Object.entries(inputs.attributes ?? {})) {
    if (typeof value === "string") {
      if (node.getAttribute(name) !== value) node.setAttribute(name, value);
    } else if (value === undefined) node.removeAttribute(name);
    else node.toggleAttribute(name, value);
  }
  for (const [name, value] of Object.entries(inputs.properties ?? {})) {
    if (!Object.is(Reflect.get(node, name), value)) Reflect.set(node, name, value);
  }
  inputs.attached?.(node);
}

/** Compose through the built publication contract without importing the child's class. */
class Placement extends AsyncDirective {
  private requested: { runtime: BrowserRuntime; tag: string } | undefined;
  private node: HTMLElement | undefined;
  private inputs: PlacementProperties = {};

  constructor(part: PartInfo) {
    super(part);
    if (part.type !== PartType.CHILD) throw new Error("Place an element as a child");
  }

  render(host: HTMLElement, tag: string, inputs: PlacementProperties = {}) {
    this.inputs = inputs;
    const runtime = runtimeFor(host.ownerDocument);
    if (this.requested?.tag === tag && this.requested.runtime === runtime) {
      if (this.node) configure(this.node, inputs);
      return noChange;
    }
    const requested = { runtime, tag };
    this.requested = requested;
    this.node = undefined;
    this.load(requested);
    return nothing;
  }

  private load(requested: NonNullable<Placement["requested"]>) {
    void requested.runtime.place("printers", requested.tag).then(
      (node) => {
        if (!this.isConnected || this.requested !== requested) return;
        this.node = node;
        configure(node, this.inputs);
        this.setValue(node);
      },
      () => {
        if (this.isConnected && this.requested === requested) {
          this.setValue(html`<p role="alert">This printer view could not load. Reload the page to try again.</p>`);
        }
      },
    );
  }

  protected override reconnected() {
    if (this.requested && !this.node) this.load(this.requested);
  }
}

export const publication = directive(Placement);
