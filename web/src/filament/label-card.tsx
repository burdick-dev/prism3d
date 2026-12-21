import { useState } from "react";
import { appHref } from "../app-path";
import "./label-card.css";

/** The id of a label card's first choice, which a header's Print label brings into view. */
export const LABEL_FIELD = "label-file-type";

type Format = "png" | "svg" | "pdf";
type Rgb = "hex" | "rgb" | "none";

const FORMATS: [Format, string][] = [
  ["png", "PNG"],
  ["svg", "SVG"],
  ["pdf", "PDF"],
];

const RGBS: [Rgb, string][] = [
  ["hex", "RGB text"],
  ["rgb", "RGB codes"],
  ["none", "No RGB"],
];

/**
 * What a slot can show (ADR 0017): only values that stay true as the spool is used or moved. Home
 * is a spool's own, so only a library label offers it.
 */
const SLOTS: [string, string][] = [
  ["nozzle", "Nozzle"],
  ["bed", "Bed"],
  ["dry", "Dry"],
  ["td", "TD"],
  ["fan", "Fan"],
  ["chamber", "Chamber"],
  ["max_flow", "Max flow"],
  ["density", "Density"],
  ["home", "Home"],
  ["empty", "Empty"],
];

/** A library label's slots until others are chosen. */
export const SPOOL_SLOTS = ["nozzle", "bed", "dry", "chamber"];

/** Which label: one spool's library label or one color's catalog label. */
export type LabelOf = { spool: string } | { color: string };

/** The label's address in the filament service for these choices. */
export function labelHref(of: LabelOf, format: Format, rgb: Rgb, slots: string[], download = false): string {
  const path = "spool" in of ? `spools/${of.spool}` : `colors/${encodeURIComponent(of.color)}`;
  const query = new URLSearchParams({ rgb });
  slots.forEach((slot, index) => {
    query.set(`slot${index + 1}`, slot);
  });
  if (download) query.set("download", "");
  return appHref(`/api/filament/labels/${path}.${format}?${query}`);
}

/**
 * A label to print, previewed as the printer draws it, with its file type, RGB line and four slots
 * (Figma: Library label 143:2402, Catalog label 177:3471).
 */
export function LabelCard({ of, revision = 0 }: { of: LabelOf; revision?: number }) {
  const spool = "spool" in of;
  const [format, setFormat] = useState<Format>("png");
  const [rgb, setRgb] = useState<Rgb>("hex");
  const [slots, setSlots] = useState(spool ? SPOOL_SLOTS : ["nozzle", "bed", "dry", "td"]);
  const offered = spool ? SLOTS : SLOTS.filter(([slot]) => slot !== "home");
  const pick = (index: number, slot: string) => setSlots(slots.map((old, at) => (at === index ? slot : old)));
  const title = spool ? "Library label" : "Catalog label";
  return (
    <section className="label-card" aria-labelledby="label-title">
      <header>
        <h2 id="label-title">{title}</h2>
        <p>Classic · 40 × 30 mm</p>
      </header>
      {/* `v` is ignored by the service; a new revision makes the browser draw the label again. */}
      <img
        className="label-preview"
        src={`${labelHref(of, "png", rgb, slots)}&v=${revision}`}
        alt={`${title} preview`}
      />
      <div className="label-choices">
        <Choice id={LABEL_FIELD} label="File type" value={format} options={FORMATS} onPick={setFormat} />
        <Choice label="RGB" value={rgb} options={RGBS} onPick={setRgb} />
        {slots.map((slot, index) => (
          <Choice
            key={`slot${index + 1}`}
            label={`Slot ${index + 1}`}
            value={slot}
            options={offered}
            onPick={(next) => pick(index, next)}
          />
        ))}
      </div>
      {/* Figma leads a library label with View and a catalog label with Download. */}
      <div className="label-actions">
        <a
          className={`pill ${spool ? "primary" : "secondary"}`}
          href={labelHref(of, format, rgb, slots)}
          target="_blank"
          rel="noreferrer"
        >
          View
        </a>
        <a
          className={`pill ${spool ? "secondary" : "primary"}`}
          href={labelHref(of, format, rgb, slots, true)}
          download
        >
          Download
        </a>
      </div>
      <p className="label-note">
        View opens the label in a new tab to print. Download saves it as PNG, SVG or PDF; Labelife and most
        label-printer apps import PNG. The QR code opens this {spool ? "spool" : "color"}.
      </p>
    </section>
  );
}

function Choice<Value extends string>({
  id,
  label,
  value,
  options,
  onPick,
}: {
  id?: string;
  label: string;
  value: Value;
  options: [Value, string][];
  onPick: (value: Value) => void;
}) {
  return (
    <label>
      <span>{label}</span>
      <select id={id} value={value} onChange={(event) => onPick(event.target.value as Value)}>
        {options.map(([option, name]) => (
          <option key={option} value={option}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
}

/** Brings a page's label card into view, ready to choose, for the header's Print label. */
export function toLabel() {
  const field = document.getElementById(LABEL_FIELD);
  field?.scrollIntoView?.({ block: "center" });
  field?.focus();
}
