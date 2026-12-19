import { useState } from "react";
import { Banner } from "../../ui";
import { labelTab, showLabel } from "../add-spool/new-label";
import { navigate, useArrivalFocus } from "../data/location";
import { getOnOrder, type OnOrderSpool, receiveSpools, receiving } from "../data/on-order";
import { getPlaces, type PlaceCard, type Places } from "../data/places";
import { keys, refresh, useRead } from "../data/query";
import { MY_SPOOLS } from "../data/remembered-search";
import { Link } from "../link";
import { ChoosePlace } from "./choose-place";
import { Confirm, Received } from "./receipt";
import { placeText, type Spot, spotChoiceOf, useSpot } from "./spot-choice";
import "../invoice/invoice.css";

export { RECEIVE } from "../data/on-order";

/** Where Cancel goes: the On order list. */
const BACK = `${MY_SPOOLS}?ordered=true`;

type Done = { spools: OnOrderSpool[]; place: string; waiting: number; labels: boolean };

/** An order: its number at its store, as two stores may use the same number. */
const orderOf = (spool: OnOrderSpool) => `${spool.seller ?? ""}\u0000${spool.order_number ?? ""}`;

/** How many other spools of the same order are still on order once `received` are in. */
function waitingOf(all: OnOrderSpool[], received: OnOrderSpool[]): number {
  const orders = new Set(received.filter((spool) => spool.order_number).map(orderOf));
  const codes = new Set(received.map((spool) => spool.code));
  return all.filter((spool) => orders.has(orderOf(spool)) && !codes.has(spool.code)).length;
}

type Receiving = { all: OnOrderSpool[]; spools: OnOrderSpool[]; target: PlaceCard; spot: Spot; labels: boolean };

/** Sends Receive and keeps whether it is on its way and what went wrong. */
function useReceiving(onDone: (done: Done) => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const receive = async ({ all, spools, target, spot, labels }: Receiving) => {
    const tab = labelTab(labels);
    setBusy(true);
    const saved = await receiveSpools(
      spools.map((spool) => spool.code),
      target.code,
      spotChoiceOf(target, spot),
    );
    setBusy(false);
    showLabel(tab, saved.ok ? spools[0].code : undefined);
    if (!saved.ok) return setError(saved.error);
    setError(null);
    void refresh(keys.onOrder);
    onDone({ spools, place: placeText(target, spot), waiting: waitingOf(all, spools), labels });
  };
  return { busy, error, receive };
}

const titles = { place: "Receive a spool", confirm: "Confirm receipt", done: "Spool received" };

function useReceivePage(search: string) {
  const codes = receiving(search);
  const onOrder = useRead<OnOrderSpool[]>(keys.onOrder, getOnOrder);
  const places = useRead<Places>(keys.places, getPlaces);
  const choice = useSpot();
  const [confirming, setConfirming] = useState(false);
  const [done, setDone] = useState<Done | null>(null);
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const sending = useReceiving((next) => {
    setDone(next);
    heading.current?.focus();
  });
  return { codes, onOrder, places, choice, confirming, setConfirming, done, heading, sending };
}

type Page = ReturnType<typeof useReceivePage>;

function stepOf(page: Page): keyof typeof titles {
  if (page.done) return "done";
  return page.confirming ? "confirm" : "place";
}

/**
 * Receive (#361, Figma 729:281–729:285): the spools on order that arrived go into a place, alone
 * or several from an order together, and so into stock.
 */
export function Receive({ search }: { search: string }) {
  const page = useReceivePage(search);
  return (
    <div className="add-from-invoice">
      <header className="filament-header">
        <h1 ref={page.heading} tabIndex={-1}>
          {titles[stepOf(page)]}
        </h1>
      </header>
      {page.onOrder.error ? (
        <Banner>The spools on order could not be read. Reload the page to try again.</Banner>
      ) : null}
      <Body page={page} />
    </div>
  );
}

function Body({ page }: { page: Page }) {
  if (page.done) return <Received {...page.done} />;
  const all = page.onOrder.value;
  if (!all) return null;
  const spools = all.filter((spool) => page.codes.includes(spool.code));
  const missing = page.codes.filter((code) => !spools.some((spool) => spool.code === code));
  if (missing.length || !spools.length) return <Missing codes={missing} />;
  return page.confirming ? <ConfirmStep page={page} all={all} spools={spools} /> : <PlaceStep page={page} />;
}

function PlaceStep({ page }: { page: Page }) {
  return (
    <ChoosePlace
      title={`${page.codes.join(", ")} · Choose a place`}
      single={page.codes.length === 1}
      places={page.places.value?.places ?? null}
      unread={page.places.error !== null}
      choice={page.choice}
      back={BACK}
      onContinue={() => page.setConfirming(true)}
      aside={
        <aside className="invoice-card">
          <h2>Still on order</h2>
          <p className="invoice-note">Choosing a place does not receive the spool until you confirm.</p>
        </aside>
      }
    />
  );
}

function ConfirmStep({ page, all, spools }: { page: Page; all: OnOrderSpool[]; spools: OnOrderSpool[] }) {
  const { choice, sending } = page;
  const target = page.places.value?.places.find((place) => place.code === choice.spot.place);
  if (!target) return <PlaceGone onChange={() => page.setConfirming(false)} />;
  return (
    <Confirm
      spools={spools}
      place={placeText(target, choice.spot)}
      busy={sending.busy}
      error={sending.error}
      onReceive={(labels) => void sending.receive({ all, spools, target, spot: choice.spot, labels })}
      onChange={() => page.setConfirming(false)}
      back={() => navigate(BACK)}
    />
  );
}

/** The place chosen was removed while Receive asked to confirm it. */
function PlaceGone({ onChange }: { onChange: () => void }) {
  return (
    <div className="empty">
      <p>The place you chose is no longer there.</p>
      <button type="button" className="pill primary" onClick={onChange}>
        Choose another place
      </button>
    </div>
  );
}

/** Spools the address names that are not on order: received already, or no spool's code. */
function Missing({ codes }: { codes: string[] }) {
  const text = codes.length
    ? `${codes.join(", ")} ${codes.length === 1 ? "is" : "are"} not on order. It may have been received already.`
    : "No spool on order was chosen to receive.";
  return (
    <div className="empty">
      <p>{text}</p>
      <Link href={BACK}>Go to On order</Link>
    </div>
  );
}
