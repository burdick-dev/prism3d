import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { day } from "../data/format";
import { addTag, removeTag } from "../data/spool-changes";
import type { Spool, SpoolTag } from "../data/spools";
import { useFilamentCapabilities } from "../host";
import { SpoolDialog } from "./dialog";

/** "6A1F…C2D0": a long ID's start and end, as a phone or a Bambu tray shows it. */
const shortened = (value: string, start: number, end: number) =>
  value.length > start + end + 1 ? `${value.slice(0, start)}…${value.slice(-end)}` : value;

function tagOptions(spool: Spool, printers: boolean) {
  const archived = spool.archived_at !== null;
  const tags = printers ? spool.tags : spool.tags.filter((tag) => tag.kind === "nfc");
  const canLink = printers && !archived && !tags.some((tag) => tag.kind !== "nfc" && !tag.released_at);
  return { archived, tags, canLink };
}

/**
 * The spool's tags (Figma Tags 143:2366, phone 144:2279, used up 154:2653, RFID 267:2717 and
 * 267:2738): its QR label, which every spool has, then each NFC and RFID tag, each of which can be
 * removed. A spool in use without an RFID tag can link one from a printer's slot. A released tag
 * is free for another spool.
 */
export function Tags({
  spool,
  narrow,
  onAdd,
  onLink,
  onChanged,
}: {
  spool: Spool;
  narrow: boolean;
  onAdd: () => void;
  /** Opens Link an RFID tag. */
  onLink: () => void;
  onChanged: (spool: Spool) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { archived, tags, canLink } = tagOptions(spool, useFilamentCapabilities().printers);
  const remove = async (tag: SpoolTag) => {
    setBusy(true);
    const changed = await removeTag(spool.code, tag.id);
    setBusy(false);
    if (!changed.ok) return setError(changed.error);
    setError(null);
    onChanged(changed.value);
  };
  return (
    <section className="spool-panel spool-list" aria-labelledby="tags-title">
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
          <span>{spool.code}</span>
        </li>
        {canLink ? (
          <li>
            <span>
              <strong>RFID tag</strong>
              <small>None yet</small>
            </span>
            <button type="button" className="text-link" onClick={onLink}>
              Link from slot…
            </button>
          </li>
        ) : null}
        {tags.map((tag) => (
          <TagRow key={tag.id} tag={tag} narrow={narrow} busy={busy} onRemove={() => remove(tag)} />
        ))}
      </ul>
      {error ? <Banner>{error}</Banner> : null}
    </section>
  );
}

/** "04:A2:5B:7C:91:3E:80" in full, or "Tag 6A1F…C2D0"; shorter on a phone. */
function tagDetail(tag: SpoolTag, narrow: boolean): string {
  if (tag.released_at) return `Released on ${day(tag.released_at)}, free for another spool`;
  if (tag.kind !== "nfc") return `${narrow ? "" : "Tag "}${shortened(tag.value, 4, 4)} · from the AMS`;
  return narrow ? shortened(tag.value, 8, 3) : tag.value;
}

/** One NFC or RFID tag; one still on the spool can be removed. */
function TagRow({
  tag,
  narrow,
  busy,
  onRemove,
}: {
  tag: SpoolTag;
  narrow: boolean;
  busy: boolean;
  onRemove: () => void;
}) {
  return (
    <li>
      <span>
        <strong>{tag.kind === "nfc" ? "NFC tag" : "RFID tag"}</strong>
        <small title={tag.value}>{tagDetail(tag, narrow)}</small>
      </span>
      <TagEnd tag={tag} busy={busy} onRemove={onRemove} />
    </li>
  );
}

function TagEnd({ tag, busy, onRemove }: { tag: SpoolTag; busy: boolean; onRemove: () => void }) {
  if (tag.released_at) return <span>—</span>;
  return (
    <button
      type="button"
      className="text-link"
      disabled={busy}
      aria-label={`Remove ${tag.kind === "nfc" ? "NFC" : "RFID"} tag ${tag.value}`}
      onClick={onRemove}
    >
      Remove
    </button>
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
    const added = await addTag(spool.code, value);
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
      detail={
        useFilamentCapabilities().printers
          ? "An NFC tag stuck on this spool. RFID tags are linked by the printer when the spool is loaded."
          : "An NFC tag stuck on this spool."
      }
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
