import { appHref } from "../../app-path";

/** The address part that brings a place's page to its code, for the Code links on Places. */
export const PLACE_CODE = "#place-code";

/** The id of the card's print link, which Place code and a Code link bring into view. */
const PRINT = "place-code-print";

/** The place's code in the filament service, Classic 40 × 30 mm like a spool's label. */
export const placeCodeHref = (code: string, format: "png" | "pdf") =>
  appHref(`/api/filament/labels/places/${encodeURIComponent(code)}.${format}`);

/**
 * A place's code, previewed as the printer draws it (Figma: Place code 140:2088, Place label
 * 140:2001). Its QR code opens this place's page in a phone's camera app; Print place code opens
 * the PDF in a new tab to print.
 */
export function PlaceCode({ code, name }: { code: string; name: string }) {
  return (
    <section className="place-code" aria-labelledby="place-code-title">
      <h2 id="place-code-title">Place code</h2>
      <img className="place-code-preview" src={placeCodeHref(code, "png")} alt={`Place code for ${name}`} />
      <a id={PRINT} className="pill secondary" href={placeCodeHref(code, "pdf")} target="_blank" rel="noreferrer">
        Print place code
      </a>
    </section>
  );
}

/** Brings the place's code into view, ready to print, for Place code and a Code link. */
export function toPlaceCode() {
  const print = document.getElementById(PRINT);
  print?.scrollIntoView?.({ block: "center" });
  print?.focus();
}
