import { expect, test } from "bun:test";
import { html, LitElement } from "lit";
import { SpoolGroupLayout } from "../group-layout";

class LayoutFixture extends LitElement {
  static override properties = { columns: { type: Number } };
  declare columns: number;
  private readonly layout = new SpoolGroupLayout(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return html`<div class="spool-groups" style=${`--columns: ${this.columns}; column-gap: 12px`}>
      <article data-name="A"></article>
      <article data-name="B"></article>
      <article data-name="C"></article>
    </div>`;
  }

  resize(columns: number) {
    this.columns = columns;
    // Happy DOM neither lays out cards nor emits real resize notifications.
    this.layout.hostDisconnected();
    return this.updateComplete;
  }
}

customElements.define("filament-layout-fixture", LayoutFixture);

test("masonry places each spool group in the shortest column without changing reading order", async () => {
  const fixture = new LayoutFixture();
  fixture.columns = 1;
  document.body.append(fixture);
  await fixture.updateComplete;
  const cards = [...fixture.querySelectorAll("article")];
  [300, 100, 200].forEach((height, index) => {
    const card = cards[index];
    if (card) Object.defineProperty(card, "offsetHeight", { value: height });
  });
  await fixture.resize(2);
  expect(cards.map((card) => card.dataset["name"])).toEqual(["A", "B", "C"]);
  expect(cards.map((card) => [card.style.gridColumn, card.style.gridRow])).toEqual([
    ["1", "1 / span 300"],
    ["2", "1 / span 100"],
    ["2", "113 / span 200"],
  ]);
  await fixture.resize(1);
  expect(cards.map((card) => [card.style.gridColumn, card.style.gridRow])).toEqual([
    ["", ""],
    ["", ""],
    ["", ""],
  ]);
});
