import { type ReactNode, useState } from "react";
import { placementReviewOf } from "../../placement-review";
import { Banner } from "../../ui";
import type { Color, Filament } from "../data/catalog";
import { useArrivalFocus } from "../data/location";
import { getPrinterSlot, type PrinterSlot, slotOnly, slotPath, slotPercent } from "../data/printer-slot";
import { catalogAddress } from "../data/remembered-search";
import { slotName, tagOfParams } from "../data/rfid-tags";
import { useFilament, useLoad } from "../data/use-catalog";
import { Link } from "../link";
import { Adding } from "./adding";
import { fromSlot } from "./form";
import { useWhichSpool, WhichSpool } from "./which-spool";

/**
 * Add a spool for the spool in a printer's slot (#12, Figma 223:3426), opened from the printer
 * card's Add this spool: filled in with the color the catalog matches, the slot's RFID tag, the
 * AMS and position or external holder it is in, and what is left. A slot a spool already has opens nothing new.
 * When you have spools of its color without an RFID tag, it first asks which of them it is.
 */
export function AddFromSlot({ params }: { params: URLSearchParams }) {
  const key = params.toString();
  const { value: slot, error } = useLoad<PrinterSlot>(key, () => getPrinterSlot(params));
  const back = (
    <Link className="back" href="/">
      ← Printers
    </Link>
  );
  const tagged = Boolean(params.get("tag_kind") && params.get("tag"));
  const chosen = chosenColor(params);
  if (slot && (chosen ?? slot.color) && !slot.spool && tagged) {
    return <Matched slot={{ ...slot, color: chosen ?? slot.color }} params={params} back={back} />;
  }
  return (
    <>
      {back}
      {error ? <Banner>{error}</Banner> : null}
      {slot ? <Unmatched slot={slot} params={params} /> : null}
      {!slot && !error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
    </>
  );
}

function Matched({ slot, params, back }: { slot: PrinterSlot; params: URLSearchParams; back: ReactNode }) {
  const { page, missing, error } = useFilament(slot.color?.filament_id ?? "");
  const color = page?.filament.colors.find((each) => each.id === slot.color?.color_id) ?? null;
  if (missing || (page && !color)) {
    return (
      <>
        {back}
        <Unmatched slot={{ ...slot, color: null }} params={params} />
      </>
    );
  }
  if (page && color) {
    return <SlotForm key={color.id} slot={slot} params={params} back={back} filament={page.filament} color={color} />;
  }
  return (
    <>
      {back}
      {error ? <Banner>{error}</Banner> : null}
      {!error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
    </>
  );
}

/**
 * The form for the slot's spool. Save waits until your spools without an RFID tag are read and,
 * when some are of the slot's color, you have said it is none of them.
 */
function SlotForm({
  slot: answer,
  params,
  back,
  filament,
  color,
}: {
  slot: PrinterSlot;
  params: URLSearchParams;
  back: ReactNode;
  filament: Filament;
  color: Color;
}) {
  // Keep the reviewed slot and its proof with the draft, even if the lookup refetches.
  const [slot] = useState(answer);
  const tag = tagOfParams(params);
  const which = useWhichSpool(tag ? color.id : null);
  const placementReview = placementReviewOf(slot.placement_review);
  const form = { ...fromSlot(color, tag, slot.place, slotPercent(params)), placementReview };
  const from = { form, printer: slot.place?.name ?? null, slot: slotWhere(slot, params), search: slotOnly(params) };
  const placed = slot.placed?.code;
  const where = slot.place ? slotName(slot.place.name, slot.place.position) : slotPath(params);
  return (
    <>
      <Adding
        filament={filament}
        color={color}
        back={back}
        from={from}
        held={Boolean(tag) && !which.ready}
        notice={<SlotNotice unread={Boolean(tag) && which.unread} placed={placed} />}
      />
      {tag && which.asking && which.spools ? (
        <WhichSpool
          colorId={color.id}
          tag={tag}
          placementReview={placementReview}
          where={where}
          placed={placed}
          spools={which.spools}
          onNew={which.answer}
        />
      ) : null}
    </>
  );
}

const UNREAD_UNTAGGED = "Your spools without an RFID tag could not be read. Reload the page to try again.";

function SlotNotice({ unread, placed }: { unread: boolean; placed?: string | undefined }) {
  return (
    <>
      {unread ? <Banner>{UNREAD_UNTAGGED}</Banner> : null}
      {placed ? <p>Saving moves spool {placed} to Holding.</p> : null}
    </>
  );
}

/** "Position 3" in an AMS place, nothing more on an external holder's place, or the slot as the printer names it. */
function slotWhere(slot: PrinterSlot, params: URLSearchParams): string | null {
  if (!slot.place) return slotPath(params);
  return slot.place.position === null ? null : `Position ${slot.place.position}`;
}

/** A color chosen in the catalog for the slot, which wins over the one the slot matched. */
function chosenColor(params: URLSearchParams): PrinterSlot["color"] {
  const filament = params.get("chosen_filament");
  const color = params.get("chosen_color");
  return filament && color ? { filament_id: filament, color_id: color } : null;
}

/** A slot that already has a spool, has no tag, or matches no catalog color. */
function Unmatched({ slot, params }: { slot: PrinterSlot; params: URLSearchParams }) {
  const heading = useArrivalFocus<HTMLHeadingElement>();
  if (slot.spool) {
    return (
      <div className="empty">
        <h1 ref={heading} tabIndex={-1}>
          Already one of your spools
        </h1>
        <p>This slot's RFID tag is on spool {slot.spool.code}.</p>
        <Link href={`/filament/spools/${slot.spool.code}`}>Open spool {slot.spool.code}</Link>
      </div>
    );
  }
  const described = [params.get("brand"), params.get("product")].filter(Boolean).join(" ") || "this filament";
  const reason = params.get("tag")
    ? `The catalog has no color of ${described} close to ${params.get("color") ?? "the slot's color"}.`
    : "This slot has no RFID tag, so it can't be added from the printer.";
  return (
    <div className="empty">
      <h1 ref={heading} tabIndex={-1}>
        Color not found
      </h1>
      <p>{reason} Choose its color from the catalog to add it.</p>
      <Link href={catalogAddress()}>Go to the catalog</Link>
    </div>
  );
}
