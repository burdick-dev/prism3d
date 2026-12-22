import { useState } from "react";
import { Banner } from "../../ui";
import { orderPlaces, type PlaceCard } from "../data/places";

/**
 * Edit order: the storage places as a list to move up and down (not drawn in Figma). Boxes and
 * printers keep their own order after them.
 */
export function EditOrder({
  places,
  onSaved,
  onClose,
}: {
  places: PlaceCard[];
  onSaved: () => void;
  onClose: () => void;
}) {
  const [order, setOrder] = useState(places);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const swap = (index: number, by: number) =>
    setOrder((list) => {
      const [moved, other] = [list[index], list[index + by]];
      if (!moved || !other) return list;
      const next = [...list];
      next[index] = other;
      next[index + by] = moved;
      return next;
    });
  const save = async () => {
    setBusy(true);
    const saved = await orderPlaces(order.map((place) => place.code));
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    onSaved();
    onClose();
  };
  return (
    <section className="place-card place-order" aria-label="Order of places">
      <header className="place-head">
        <div>
          <h3>Order of places</h3>
          <p>Places shows your storage in this order.</p>
        </div>
      </header>
      <ol>
        {order.map((place, index) => (
          <li key={place.code}>
            <strong>{place.name}</strong>
            <button
              type="button"
              className="pill secondary"
              aria-label={`Move ${place.name} up`}
              disabled={index === 0}
              onClick={() => swap(index, -1)}
            >
              ↑
            </button>
            <button
              type="button"
              className="pill secondary"
              aria-label={`Move ${place.name} down`}
              disabled={index === order.length - 1}
              onClick={() => swap(index, 1)}
            >
              ↓
            </button>
          </li>
        ))}
      </ol>
      {error ? <Banner>{error}</Banner> : null}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={busy} onClick={onClose}>
          Cancel
        </button>
        <button type="button" className="pill primary" disabled={busy} onClick={save}>
          {busy ? "Saving…" : "Save order"}
        </button>
      </div>
    </section>
  );
}
