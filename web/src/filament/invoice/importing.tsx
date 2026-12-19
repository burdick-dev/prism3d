import { type ReactNode, useRef, useState } from "react";
import { labelTab, showLabel } from "../add-spool/new-label";
import type { InvoiceLine, InvoiceReview } from "../data/invoice";
import { getPlaces, type PlaceCard, type Places } from "../data/places";
import { keys, useRead } from "../data/query";
import { mySpoolsAddress } from "../data/remembered-search";
import { ChoosePlace } from "../receive/choose-place";
import { placeText, type Spot, spotChoiceOf, useSpot } from "../receive/spot-choice";
import { ArrivalStep, LabelsStep, type Order } from "./arrival";
import { type Edits, spoolsOf, totalOf } from "./edits";
import { type Added, CheckStep, Done, Failed, Unknown } from "./imported";
import {
  type Arrival,
  countedNames,
  type Imported,
  importPurchase,
  type Purchase,
  purchaseLines,
  spoolNames,
} from "./purchase";

type Step = "arrival" | "place" | "labels" | "check" | "failed" | "unknown" | "done";

/** Each step's page title; Done's depends on whether the spools arrived. */
const titles: Record<Exclude<Step, "done">, string> = {
  arrival: "Have the spools arrived?",
  place: "Where will these go?",
  labels: "Print labels?",
  check: "Check and import",
  failed: "Import was not saved",
  unknown: "Import not confirmed",
};

/** The title of the import's first step. */
export const ARRIVAL_TITLE = titles.arrival;

const doneTitle = (onOrder: boolean) => (onOrder ? "Added on order" : "Spools imported");

type Props = {
  review: InvoiceReview;
  lines: InvoiceLine[];
  edits: Edits;
  /** Back to the review, its changes kept. */
  onBack: () => void;
  onTitle: (title: string) => void;
};

/** Where the spools go and its words: on order, or the place chosen; null while no place is. */
function arrivalOf(onOrder: boolean, target: PlaceCard | undefined, spot: Spot): Where | null {
  if (onOrder) return { arrival: { on_order: true }, place: null };
  if (!target) return null;
  return { arrival: { to: { place: target.code, ...spotChoiceOf(target, spot) } }, place: placeText(target, spot) };
}

type Where = { arrival: Arrival; place: string | null };

/** The step to show: the place again when the one chosen is gone, such as removed meanwhile. */
const shown = (step: Step, where: Where | null): Step =>
  where === null && (step === "labels" || step === "check") ? "place" : step;

const titleOf = (step: Step, onOrder: boolean) => (step === "done" ? doneTitle(onOrder) : titles[step]);

/** Sends the import and keeps whether it is on its way; the first label opens when asked for. */
function useSaving(onDone: (added: Imported) => void, onFailed: (error: string, refused: boolean) => void) {
  const [busy, setBusy] = useState(false);
  const save = async (purchase: Purchase, labels: boolean) => {
    const tab = labelTab(labels);
    setBusy(true);
    const saved = await importPurchase(purchase);
    setBusy(false);
    showLabel(tab, saved.ok ? saved.value.spools[0]?.code : undefined);
    if (saved.ok) onDone(saved.value);
    else onFailed(saved.error, saved.refused === true);
  };
  return { busy, save };
}

function useImporting({ review, lines, edits, onTitle }: Props) {
  const [step, setStep] = useState<Step>("arrival");
  const [onOrder, setOnOrder] = useState(false);
  // Asked only of spools that arrived.
  const [labels, setLabels] = useState(false);
  const [error, setError] = useState("");
  const [added, setAdded] = useState<Added | null>(null);
  const choice = useSpot();
  const places = useRead<Places>(keys.places, getPlaces);
  const target = places.value?.places.find((place) => place.code === choice.spot.place);
  const names = spoolNames(lines, edits);
  const go = (next: Step) => {
    setStep(next);
    onTitle(titleOf(next, onOrder));
  };
  const saving = useSaving(
    (imported) => {
      setAdded({ codes: imported.spools.map((spool) => spool.code), names, labels, place: sent.current });
      go("done");
    },
    (text, refused) => {
      setError(text);
      go(refused ? "failed" : "unknown");
    },
  );
  const order = (to: boolean) => {
    setOnOrder(to);
    go(to ? "check" : "place");
  };
  // Where the spools were sent, kept for the outcome whatever the places say after.
  const sent = useRef<string | null>(null);
  const save = ({ arrival, place }: Where) => {
    sent.current = place;
    return saving.save({ order: review.order, lines: purchaseLines(lines, edits), ...arrival }, labels);
  };
  return {
    step,
    go,
    onOrder,
    order,
    labels,
    setLabels,
    busy: saving.busy,
    error,
    added,
    choice,
    places,
    target,
    names,
    save,
  };
}

type Flow = ReturnType<typeof useImporting>;

type Context = { flow: Flow; order: Order; where: Where | null; onBack: () => void };

type Views = Record<Step, (context: Context) => ReactNode>;

const views: Views = {
  arrival: ({ flow, order, onBack }) => (
    <ArrivalStep {...order} onArrived={() => flow.order(false)} onOrdered={() => flow.order(true)} onBack={onBack} />
  ),
  place: ({ flow, order }) => (
    <ChoosePlace
      title="Choose a place"
      single={order.spools === 1}
      places={flow.places.value?.places ?? null}
      unread={flow.places.error !== null}
      choice={flow.choice}
      back={mySpoolsAddress()}
      onContinue={() => flow.go("labels")}
      aside={
        <aside className="invoice-card" aria-label="Arrived">
          <h2>Arrived</h2>
          <p className="invoice-note">
            This place applies to all imported rolls. You can move individual spools later.
          </p>
        </aside>
      }
    />
  ),
  labels: ({ flow, order, where }) => (
    <LabelsStep
      {...order}
      place={where?.place ?? ""}
      onLabels={(labels) => {
        flow.setLabels(labels);
        flow.go("check");
      }}
      onChange={() => flow.go("place")}
    />
  ),
  check: ({ flow, order, where }) => (
    <CheckStep
      {...order}
      place={where?.place ?? null}
      labels={flow.labels}
      counted={countedNames(flow.names)}
      busy={flow.busy}
      onImport={() => where && void flow.save(where)}
      onBack={() => flow.go(flow.onOrder ? "arrival" : "labels")}
    />
  ),
  failed: ({ flow, onBack }) => <Failed error={flow.error} counted={countedNames(flow.names)} onAgain={onBack} />,
  unknown: () => <Unknown />,
  done: ({ flow, order }) => (flow.added ? <Done {...order} added={flow.added} /> : null),
};

/**
 * Importing a reviewed purchase (#361, Figma 729:250–729:275): whether the spools arrived, their
 * place and labels when they did, a last check, then the spools added, all or none.
 */
export function Importing(props: Props) {
  const flow = useImporting(props);
  const order: Order = {
    order: props.review.order,
    spools: spoolsOf(props.lines),
    total: totalOf(props.lines),
  };
  const where = arrivalOf(flow.onOrder, flow.target, flow.choice.spot);
  return views[shown(flow.step, where)]({ flow, order, where, onBack: props.onBack });
}
