import { html, LitElement, nothing, type TemplateResult } from "lit";
import { type SectionContext, settingsHref } from "../../../shared/web/src/settings";

export function settingsLink(settings: SectionContext, path: string, label: string) {
  const href = settingsHref(settings.ingressPath, path);
  return html`<a href=${href} @click=${(event: MouseEvent) => {
    event.preventDefault();
    settings.navigate(href);
  }}>${label}</a>`;
}

// A settings contribution is configured before it connects, and configured again on a pane change.
export function contribution(render: (settings: SectionContext) => TemplateResult | typeof nothing) {
  return class extends LitElement {
    static override properties = { settings: { attribute: false } };
    declare settings: SectionContext | undefined;

    protected override createRenderRoot() {
      return this;
    }

    protected override render() {
      return this.settings?.visible ? render(this.settings) : nothing;
    }
  };
}
