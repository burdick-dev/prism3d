import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { day } from "../data/format";
import { addTag, removeTag } from "../data/spool-changes";
import type { Spool, SpoolTag } from "../data/spools";
import { SpoolDialog } from "./dialog";

/** "6A1F…C2D0": a long ID's start and end, as a phone or a Bambu tray shows it. */
const shortened = (value: string, start: number, end: number) =>
  value.length > start + end + 1 ? `${value.slice(0, start)}…${value.slice(-end)}` : value;

/**
 * The spool's tags (Figma Tags 143:2366, phone 144:2279, used up 154:2653): its QR label, which
 * every spool has, then each NFC and Bambu RFID tag. An NFC tag was typed by hand, so it can be
 * removed; a Bambu RFID tag is the AMS's to link. A released tag is free for another spool.
 */
export function Tags({
  spool,
  narrow,
  onAdd,
  onChanged,
}: {
  spool: Spool;
  narrow: boolean;
  onAdd: () => void;
  onChanged: (spool: Spool) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const archived = spool.archived_at !== null;
  const remove = async (tag: SpoolTag) => {
    setBusy(true);
    const changed = await removeTag(spool.number, tag.id);
    setBusy(false);
    if (!changed.ok) return setError(changed.error);
    setError(null);
    onChanged(changed.value);
  };
  const row = (tag: SpoolTag) => {
    const name = tag.kind === "nfc" ? "NFC tag" : "Bambu RFID";
    const id = tag.kind === "nfc" ? (narrow ? shortened(tag.value, 8, 3) : tag.value) : shortened(tag.value, 4, 4);
    const detail = tag.released_at
      ? `Released on ${day(tag.released_at)}, free for another spool`
      : tag.kind === "nfc"
        ? id
        : `${narrow ? "" : "Tag "}${id}`;
    let end = <span>—</span>;
    if (!tag.released_at && tag.kind === "nfc") {
      end = (
        <button
          type="button"
          className="text-link"
          disabled={busy}
          aria-label={`Remove NFC tag ${tag.value}`}
          onClick={() => remove(tag)}
        >
          Remove
        </button>
      );
    } else if (!tag.released_at) end = <span>{narrow ? "AMS" : "From the AMS"}</span>;
    return (
      <li key={tag.id}>
        <span>
          <strong>{name}</strong>
          <small title={tag.value}>{detail}</small>
        </span>
        {end}
      </li>
    );
  };
  return (
    <section className="spool-panel spool-tags" aria-labelledby="tags-title">
      <header>
        <h2 id="tags-title">Tags</h2>
        {/* A used up spool has let its tags go; it takes a new one once it is put back. */}
        {archived ? null : (
          <button type="button" className="text-link" onClick={onAdd}>
            {narrow ? "Add" : "Add a tag"}
          </button>
        )}
      </header>
      <ul>
        <li>
          <span>
            <strong>QR label</strong>
            <small>{archived ? "Still opens this spool" : "Opens this spool"}</small>
          </span>
          <span>#{spool.number}</span>
        </li>
        {spool.tags.map(row)}
      </ul>
      {error ? <Banner>{error}</Banner> : null}
    </section>
  );
}

/** Add a tag (Figma: Laptop dialog · Add a tag): an NFC tag's ID, typed or from a USB reader. */
export function AddTag({
  spool,
  onChanged,
  onClose,
}: {
  spool: Spool;
  onChanged: (spool: Spool) => void;
  onClose: () => void;
}) {
  const [value, setValue] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!value.trim()) return setError("Type the tag's ID.");
    setBusy(true);
    const added = await addTag(spool.number, value);
    setBusy(false);
    if (!added.ok) return setError(added.error);
    onChanged(added.value);
    onClose();
  };
  const close = () => {
    if (!busy) onClose();
  };
  return (
    <SpoolDialog
      title="Add a tag"
      detail="An NFC tag stuck on this spool. Bambu RFID tags are linked by the AMS."
      className="add-tag"
      onClose={close}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        <label>
          <span>NFC tag ID</span>
          <input
            value={value}
            placeholder="Type its ID"
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setValue(event.target.value)}
          />
        </label>
        <p className="spool-note">
          A USB NFC reader that types the tag ID works in this field too. A tag already on another spool is refused
          until that spool is used up or the tag is removed from it.
        </p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" disabled={busy} onClick={close}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? "Adding…" : "Add tag"}
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}
