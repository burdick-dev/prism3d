import { html, LitElement, nothing } from "lit";
import { orderPlaces, type PlaceCard } from "../data/places";
import { banner } from "../ui";
import { placeHead } from "./place-card";

class EditOrder extends LitElement {
  static override properties = {
    places: { attribute: false },
    onClose: { attribute: false },
  };
  declare places: PlaceCard[] | undefined;
  declare onClose: (() => void) | undefined;
  private order: PlaceCard[] | undefined;
  private error: string | null = null;
  private busy = false;

  protected override createRenderRoot() {
    return this;
  }

  private swap(index: number, offset: number) {
    const order = [...(this.order ?? this.places ?? [])];
    const moved = order[index];
    const other = order[index + offset];
    if (!moved || !other) return;
    order[index] = other;
    order[index + offset] = moved;
    this.order = order;
    this.requestUpdate();
  }

  private async save() {
    if (this.busy) return;
    this.busy = true;
    this.requestUpdate();
    try {
      const saved = await orderPlaces((this.order ?? this.places ?? []).map((place) => place.code));
      if (saved.ok) this.close();
      else this.error = saved.error;
    } catch {
      this.error = "The order could not be saved. Try again.";
    } finally {
      this.busy = false;
      this.requestUpdate();
    }
  }

  private close() {
    if (this.isConnected) this.onClose?.();
  }

  protected override render() {
    const order = this.order ?? this.places ?? [];
    return html`<section class="filament-places-card place-card place-order" aria-label="Order of places">
      ${placeHead("Order of places", "Places shows your storage in this order.")}
      <ol class="filament-places-order-list">${order.map(
        (place, index) => html`<li class="filament-places-order-item">
        <strong class="filament-places-order-name">${place.name}</strong>
        <button type="button" class="filament-inventory-pill pill secondary" aria-label=${`Move ${place.name} up`} ?disabled=${index === 0 || this.busy}
          @click=${() => this.swap(index, -1)}>↑</button>
        <button type="button" class="filament-inventory-pill pill secondary" aria-label=${`Move ${place.name} down`}
          ?disabled=${index === order.length - 1 || this.busy} @click=${() => this.swap(index, 1)}>↓</button>
      </li>`,
      )}</ol>
      ${this.error ? banner(this.error) : nothing}
      <div class="filament-places-actions-end spool-actions">
        <button type="button" class="filament-inventory-pill pill secondary" ?disabled=${this.busy} @click=${this.close}>Cancel</button>
        <button type="button" class="filament-inventory-pill pill primary" ?disabled=${this.busy} @click=${this.save}>
          ${this.busy ? "Saving…" : "Save order"}
        </button>
      </div>
    </section>`;
  }
}

customElements.define("filament-edit-place-order", EditOrder);
