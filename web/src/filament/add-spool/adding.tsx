import { type ReactNode, useState } from "react";
import { Banner } from "../../ui";
import { addSpools } from "../data/add-spools";
import type { Color, Filament } from "../data/catalog";
import { FROM_PRINTERS, navigate, useArrivalFocus } from "../data/location";
import { withFrom } from "../data/printer-slot";
import { tagOfSlot } from "../data/rfid-tags";
import { useNarrow } from "../data/use-narrow";
import { useNextNumber } from "../data/use-spools";
import { LinkRfidTag } from "../spool-page/link-rfid-tag";
import { FilamentCard, SizeCard, TagsCard, ThisSpoolCard } from "./cards";
import { amount, blank, type Form, request } from "./form";
import { labelTab, NewLabel, SaveButtons, showLabel } from "./new-label";

/** A spool in a printer's slot (Figma 223:3426): its form filled in, and where it is. */
export type FromSlot = {
  form: Form;
  /** The AMS or external holder the slot is, when the filament service has one: "H2D Workshop A". */
  printer: string | null;
  /** "Position 3" in that AMS, or "AMS 1 › Slot 3" without a place; none on an external holder. */
  slot: string | null;
  /** The slot's parameters, carried through the catalog when another color is chosen. */
  search: string;
};

type AddingProps = {
  filament: Filament;
  color: Color;
  back: ReactNode;
  from?: FromSlot;
  /** Save waits, such as until the slot's spool is known not to be one you have. */
  held?: boolean;
  /** Shown above Save, such as why it waits. */
  notice?: ReactNode;
  /** The form filled in, such as from a spool by Add another like this. */
  initial?: Form;
};

/** The Add a spool form for one catalog color, blank or filled in from a printer's slot. */
export function Adding({ filament, color, back, from, held = false, notice, initial }: AddingProps) {
  const narrow = useNarrow();
  const next = useNextNumber();
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const [form, setForm] = useState<Form>(() => from?.form ?? initial ?? blank(color));
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [picking, setPicking] = useState(false);

  async function save(print: boolean) {
    if (held) return;
    const checked = request(form, color);
    if (!checked.ok) return setFailure(checked.error);
    const tab = labelTab(print);
    setSaving(true);
    try {
      const added = await addSpools(checked.body);
      const [first] = added.ok ? added.numbers : [];
      showLabel(tab, first);
      if (!added.ok) return setFailure(added.error);
      // A spool added from a printer's slot keeps the way back to Printers.
      const back = from ? `?${FROM_PRINTERS}` : "";
      navigate(
        added.numbers.length === 1 && first !== undefined ? `/filament/spools/${first}${back}` : "/filament/spools",
      );
    } finally {
      setSaving(false);
    }
  }

  return (
    <form
      className="add-spool"
      onSubmit={(event) => {
        event.preventDefault();
        void save(false);
      }}
      noValidate
    >
      {back}
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          Add a spool
        </h1>
        {narrow ? null : <Intro filament={filament} color={color} from={from} />}
      </header>
      <div className="add-columns">
        <div className="add-main">
          <FilamentCard filament={filament} color={color} change={from ? changeFor(filament, from) : undefined} />
          <SizeCard color={color} form={form} setForm={setForm} />
          <ThisSpoolCard form={form} setForm={setForm} place={from ? placeOf(from) : undefined} />
          {narrow ? null : (
            <TagsCard form={form} setForm={setForm} onPickTag={from ? undefined : () => setPicking(true)} />
          )}
        </div>
        <div className="add-side">
          <NewLabel of={{ color: color.id, like: form.like }} grams={amount(form.starting, "g")} place={form.placeId} />
          {next !== null ? <NumberNote next={next} narrow={narrow} tagged={from !== undefined} /> : null}
          {notice}
          {failure ? <Banner>{failure}</Banner> : null}
          <SaveButtons saving={saving} held={held} onPrint={() => void save(true)} />
        </div>
      </div>
      {picking ? (
        <LinkRfidTag
          onLink={async (slot) => {
            // A tag is for one spool.
            setForm((current) => ({ ...current, count: "1", rfid: tagOfSlot(slot) }));
            setPicking(false);
            return null;
          }}
          onClose={() => setPicking(false)}
        />
      ) : null}
    </form>
  );
}

function Intro({ filament, color, from }: { filament: Filament; color: Color; from?: FromSlot }) {
  const named = `${filament.brand.name} ${filament.name} in ${color.name}`;
  if (!from) return <p>{named}, from the Open Filament Database.</p>;
  const where = [from.slot, from.printer].filter(Boolean).join(" on ");
  return (
    <p>
      {named}, read from {where}. Add the price and seller, then save.
    </p>
  );
}

/** Choosing another color for a slot's spool keeps the slot (#12). */
const changeFor = (filament: Filament, from: FromSlot) =>
  withFrom(`/filament/catalog/${encodeURIComponent(filament.id)}`, from.search);

/** Where a spool from a slot goes: "H2D Workshop A › Position 3", or "H2D Workshop External right". */
const placeOf = (from: FromSlot) => [from.printer, from.slot].filter(Boolean).join(" › ");

function NumberNote({ next, narrow, tagged }: { next: number; narrow: boolean; tagged: boolean }) {
  let more = ` Adding more than one numbers them from #${next} up.`;
  if (tagged) more = " Its RFID tag links it to the slot.";
  return (
    <p className="number-note">
      This spool becomes #{next}.{narrow ? null : more}
    </p>
  );
}
