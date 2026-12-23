import { html, LitElement } from "lit";
import "./layout.css";

class ProjectLayout extends LitElement {
  static override properties = {
    viewport: { attribute: false },
    tools: { attribute: false },
  };

  declare viewport: HTMLElement;
  declare tools: HTMLElement;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return html`<article aria-label="Project fixture">
      <h1>Project fixture</h1>
      <figure>${this.viewport}<figcaption>Model file preview</figcaption></figure>
      <aside aria-label="Preview inspector">${this.tools}</aside>
    </article>`;
  }
}

export { ProjectLayout as element };
