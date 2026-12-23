import { ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { labelTab, showLabel } from "../../add-spool/label";
import { focusArrival, navigate } from "../../data/location";
import { getOnOrder, type OnOrderSpool, receiveSpools, receiving } from "../../data/on-order";
import { getPlaces } from "../../data/places";
import { keys, readValue, resource } from "../../data/query";
import { MY_SPOOLS } from "../../data/remembered-search";
import { access, capabilities } from "../../host";
import { link } from "../../link";
import { choosePlace } from "../../receive/choose-place";
import { confirmReceipt, type Receipt, received, waitingOf } from "../../receive/receipt";
import { type Chosen, destinationOf, receiptPlaces, startingSpot } from "../../receive/spot-choice";
import { banner, uniqueId } from "../../ui";
import "./receive.css";

const BACK = `${MY_SPOOLS}?ordered=true`;
const titles = { place: "Receive a spool", confirm: "Confirm receipt", done: "Spool received" };
const onOrderResource = resource(keys.onOrder, getOnOrder);
const placesResource = resource(keys.places, getPlaces);

type Step =
  | { kind: "place" }
  | { kind: "confirm"; save: "idle" | "sending"; error: string | null }
  | { kind: "done"; receipt: Receipt };

class Receive extends LitElement {
  static override properties = { search: { type: String } };

  declare search: string;
  private readonly orders = new ResourceController<Awaited<ReturnType<typeof getOnOrder>>>(this);
  private readonly places = new ResourceController<Awaited<ReturnType<typeof getPlaces>>>(this);
  private readonly radioName = uniqueId("receive-place");
  private spot = startingSpot();
  private step: Step = { kind: "place" };
  private bound = false;
  private session: Session | null = null;

  constructor() {
    super();
    this.search = "";
  }

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.resetReceipt();
    super.disconnectedCallback();
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    const runtime = runtimeFor(this.ownerDocument);
    if (this.session !== runtime.session || changes.has("search")) {
      this.session = runtime.session;
      this.resetReceipt();
    }
    if (this.bound) return;
    this.bound = true;
    this.orders.use(runtime, onOrderResource);
    this.places.use(runtime, placesResource);
  }

  private resetReceipt() {
    this.step = { kind: "place" };
    this.spot = startingSpot();
  }

  protected override updated() {
    const heading = this.querySelector("h1");
    if (heading) focusArrival(heading);
  }

  protected override render() {
    const orders = readValue(this.orders.value);
    return html`<div class="filament-receive-page">
      <header class="filament-header"><h1 tabindex="-1">${titles[this.step.kind]}</h1></header>
      ${orders.error ? banner("The spools on order could not be read. Reload the page to try again.", "orders-unread") : nothing}
      ${this.body(orders.value)}
    </div>`;
  }

  private body(all: OnOrderSpool[] | null) {
    if (this.orders.value?.status === "not-installed") {
      return html`<p role="status">Filament is not installed.</p>`;
    }
    if (!this.session || access().role === "guest") return html`<p role="status">You cannot receive spools.</p>`;
    if (this.step.kind === "done") return received(this.step.receipt);
    if (!all) {
      return this.orders.value?.status === "loading" ? html`<p class="quiet" role="status">Loading…</p>` : nothing;
    }
    return this.receiveSpools(all);
  }

  private receiveSpools(all: OnOrderSpool[]) {
    const codes = receiving(this.search);
    const spools = all.filter((spool) => codes.includes(spool.code));
    const missing = codes.filter((code) => !spools.some((spool) => spool.code === code));
    if (missing.length || !spools.length) return missingSpools(missing);
    const { value, error } = readValue(this.places.value);
    const single = codes.length === 1;
    const places = receiptPlaces(value?.places ?? [], single, capabilities().printers);
    if (this.step.kind === "confirm") return this.confirmed(all, spools, destinationOf(places, this.spot));
    return choosePlace({
      title: `${codes.join(", ")} · Choose a place`,
      single,
      unread: error !== null,
      places,
      spot: this.spot,
      onSpot: (spot) => {
        this.spot = spot;
        this.requestUpdate();
      },
      back: BACK,
      onContinue: () => this.show({ kind: "confirm", save: "idle", error: null }),
      aside: html`<aside class="filament-receive-card">
        <h2 class="filament-receive-title">Still on order</h2>
        <p class="filament-receive-note">Choosing a place does not receive the spool until you confirm.</p>
      </aside>`,
      radioName: this.radioName,
      scope: "filament-receive",
    });
  }

  private confirmed(all: OnOrderSpool[], spools: OnOrderSpool[], destination: Chosen | null) {
    if (this.step.kind !== "confirm") return nothing;
    const changePlace = () => this.show({ kind: "place" });
    if (!destination) {
      return html`<div class="empty">
        <p role="status" aria-label="Place removed">The place you chose is no longer there.</p>
        <button type="button" class="pill primary filament-inventory-pill" @click=${changePlace}>Choose another place</button>
      </div>`;
    }
    return confirmReceipt({
      spools,
      place: destination.label,
      busy: this.step.save === "sending",
      error: this.step.error,
      onReceive: (labels) => void this.save(all, spools, destination, labels),
      onChange: changePlace,
      cancel: () => navigate(BACK),
    });
  }

  private show(step: Step) {
    this.step = step;
    this.requestUpdate();
  }

  private async save(all: OnOrderSpool[], spools: OnOrderSpool[], destination: Chosen, labels: boolean) {
    if (this.step.kind !== "confirm" || this.step.save === "sending") return;
    const tab = labelTab(labels);
    const pending: Step = { kind: "confirm", save: "sending", error: null };
    const search = this.search;
    const session = this.session;
    this.show(pending);
    try {
      const saved = await receiveSpools(
        spools.map((spool) => spool.code),
        destination.to,
      );
      if (!this.stillShowing(pending, search, session)) return showLabel(tab);
      showLabel(tab, saved.ok ? spools[0]?.code : undefined);
      if (!saved.ok) return this.show({ ...pending, save: "idle", error: saved.error });
      this.show({
        kind: "done",
        receipt: { spools, place: destination.label, waiting: waitingOf(all, spools), labels },
      });
      await this.updateComplete;
      if (this.isConnected && this.search === search) this.querySelector("h1")?.focus();
    } catch {
      showLabel(tab);
      if (this.stillShowing(pending, search, session)) {
        this.show({ ...pending, save: "idle", error: "The spools could not be received. Try again." });
      }
    }
  }

  private stillShowing(step: Step, search: string, session: Session | null) {
    return (
      this.isConnected &&
      this.step === step &&
      this.search === search &&
      runtimeFor(this.ownerDocument).session === session
    );
  }
}

function missingSpools(codes: readonly string[]) {
  const text = codes.length
    ? `${codes.join(", ")} ${codes.length === 1 ? "is" : "are"} not on order. It may have been received already.`
    : "No spool on order was chosen to receive.";
  return html`<div class="empty">
    <p role="status" aria-label=${codes.length ? "Spools no longer on order" : "No spools chosen"}>${text}</p>
    ${link(BACK, "Go to On order")}
  </div>`;
}

export { Receive as element };
