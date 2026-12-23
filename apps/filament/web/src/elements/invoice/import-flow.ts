import { html } from "lit";
import { labelTab, showLabel } from "../../add-spool/label";
import { SignedOut } from "../../data/errors";
import type { PlaceCard } from "../../data/places";
import { mySpoolsAddress } from "../../data/remembered-search";
import { capabilities } from "../../host";
import { type Arrival, countedNames, type Purchase } from "../../invoice/purchase";
import { storePurchase } from "../../invoice/store";
import { choosePlace } from "../../receive/choose-place";
import { destinationOf, receiptPlaces, type Spot, startingSpot } from "../../receive/spot-choice";
import {
  type Added,
  arrivalStep,
  checkStep,
  importDone,
  importRefused,
  importUnconfirmed,
  labelsStep,
  type Order,
} from "./arrival-views";
import { aside } from "./templates";

type Where = { arrival: Arrival; place: string | null; labels: boolean };
type Arrived = { kind: "arrived"; labels: boolean };
type DestinationChoice = { kind: "ordered" } | Arrived;
type Step =
  | { kind: "arrival" }
  | { kind: "place" }
  | { kind: "labels" }
  | { kind: "check"; choice: DestinationChoice }
  | { kind: "saving"; where: Where }
  | { kind: "refused"; error: string }
  | { kind: "unconfirmed" }
  | { kind: "done"; added: Added };

type Places = { places: readonly PlaceCard[]; unread: boolean };
type Options = {
  id: string;
  order: Order;
  contents: { lines: Purchase["lines"]; names: string[] };
  update: () => void;
  isCurrent: () => boolean;
  onBack: () => void;
};

export class ImportFlow {
  private step: Step = { kind: "arrival" };
  private spot: Spot = startingSpot();
  private tab: ReturnType<typeof labelTab> | undefined;
  private pending: AbortController | undefined;

  constructor(private readonly options: Options) {}

  get needsPlaces() {
    return (
      this.step.kind === "place" ||
      this.step.kind === "labels" ||
      (this.step.kind === "check" && this.step.choice.kind === "arrived")
    );
  }

  dispose() {
    this.pending?.abort();
    this.finishLabel();
  }

  title(places: Places) {
    const step = this.shown(places);
    switch (step.kind) {
      case "arrival":
        return "Have the spools arrived?";
      case "place":
        return "Where will these go?";
      case "labels":
        return "Print labels?";
      case "check":
      case "saving":
        return "Check and import";
      case "refused":
        return "Import was not saved";
      case "unconfirmed":
        return "Import not confirmed";
      case "done":
        return step.added.place === null ? "Added on order" : "Spools imported";
      default:
        return step satisfies never;
    }
  }

  view(places: Places) {
    const { order, onBack, contents } = this.options;
    const step = this.shown(places);
    switch (step.kind) {
      case "arrival":
        return arrivalStep(
          order,
          () => this.go({ kind: "place" }),
          () => this.go({ kind: "check", choice: { kind: "ordered" } }),
          onBack,
        );
      case "place":
        return this.place(places);
      case "labels":
        return labelsStep(
          order,
          this.destination(places)?.label ?? "",
          (labels) => this.go({ kind: "check", choice: { kind: "arrived", labels } }),
          () => this.go({ kind: "place" }),
        );
      case "check":
        return this.check(step.choice, places);
      case "saving":
        return checkStep({ order, ...step.where, counts: countedNames(contents.names), onImport: null, onBack: null });
      case "refused":
        return importRefused(step.error, countedNames(contents.names), onBack);
      case "unconfirmed":
        return importUnconfirmed();
      case "done":
        return importDone(order, step.added);
      default:
        return step satisfies never;
    }
  }

  private go(step: Step) {
    this.step = step;
    this.options.update();
  }

  private choices(places: Places) {
    return receiptPlaces(places.places, this.options.order.spools === 1, capabilities().printers);
  }

  private destination(places: Places) {
    return destinationOf(this.choices(places), this.spot);
  }

  private shown(places: Places): Step {
    const step = this.step;
    const needsDestination = step.kind === "labels" || (step.kind === "check" && step.choice.kind === "arrived");
    return needsDestination && !this.destination(places) ? { kind: "place" } : step;
  }

  private place(places: Places) {
    return choosePlace({
      scope: "filament-invoice",
      title: "Choose a place",
      single: this.options.order.spools === 1,
      unread: places.unread,
      places: this.choices(places),
      spot: this.spot,
      onSpot: (spot) => {
        this.spot = spot;
        // Replacing an invalidated destination needs confirmation again.
        this.go({ kind: "place" });
      },
      back: mySpoolsAddress(),
      onContinue: () => this.go({ kind: "labels" }),
      aside: aside(
        "Arrived",
        html`<p class="filament-invoice-note">This place applies to all imported rolls.
        You can move individual spools later.</p>`,
      ),
      radioName: `${this.options.id}-place`,
    });
  }

  private check(choice: DestinationChoice, places: Places) {
    const where = this.where(choice, places);
    if (!where) return this.place(places);
    return checkStep({
      order: this.options.order,
      ...where,
      counts: countedNames(this.options.contents.names),
      onImport: () => void this.save(where),
      onBack: () => this.go({ kind: choice.kind === "ordered" ? "arrival" : "labels" }),
    });
  }

  private where(choice: DestinationChoice, places: Places): Where | null {
    if (choice.kind === "ordered") return { arrival: { on_order: true }, place: null, labels: false };
    const destination = this.destination(places);
    return destination && { arrival: { to: destination.to }, place: destination.label, labels: choice.labels };
  }

  private finishLabel(code?: string) {
    const tab = this.tab;
    this.tab = undefined;
    if (tab !== undefined) showLabel(tab, code);
  }

  private async save(where: Where) {
    if (this.step.kind !== "check" || !this.options.isCurrent()) return;
    const { order, contents, isCurrent } = this.options;
    const pending = new AbortController();
    this.pending = pending;
    this.tab = labelTab(where.labels);
    this.go({ kind: "saving", where });
    const purchase: Purchase = { order: order.order, lines: contents.lines, ...where.arrival };
    try {
      const saved = await storePurchase(purchase, contents.names.length, pending.signal);
      if (!isCurrent()) return;
      if (saved.kind === "refused") return this.go({ kind: "refused", error: saved.error });
      if (saved.kind === "unconfirmed") return this.go(saved);
      const codes = saved.imported.spools.map((spool) => spool.code);
      this.finishLabel(codes[0]);
      this.go({ kind: "done", added: { codes, names: contents.names, labels: where.labels, place: where.place } });
    } catch (error) {
      if (isCurrent() && !(error instanceof SignedOut)) this.go({ kind: "unconfirmed" });
    } finally {
      this.pending = undefined;
      this.finishLabel();
    }
  }
}
