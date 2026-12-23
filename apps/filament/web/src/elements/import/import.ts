import { ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { counted } from "../../data/format";
import type { Draft, Preview } from "../../data/import";
import { introOf } from "../../data/import-intro";
import { importing } from "../../data/import-tally";
import { currentPlace, focusArrival, navigate } from "../../data/location";
import { getPlaces } from "../../data/places";
import { keys, readValue, resource } from "../../data/query";
import { MY_SPOOLS, mySpoolsAddress } from "../../data/remembered-search";
import { sections } from "../../frame";
import { signInHere } from "../../host";
import { ImportFlow } from "../../import/flow";
import { link } from "../../link";
import { banner, NarrowViewport, uniqueId } from "../../ui";
import { checkStep } from "./check";
import { syncSelections } from "./controls";
import { type FilamentView, filamentsStep } from "./filaments";
import { fileStep } from "./file";
import { placesStep, type Storage } from "./places";
import { steps } from "./steps";
import "./import.css";

type Step = 1 | 2 | 3 | 4;
const nextLabels = ["Next: filaments", "Next: places", "Next: check"];
const storagePlaces = resource(keys.places, (context) => getPlaces(context));

/** Four steps over one file and its preview; only Import sends the final write. */
class FilamentImport extends LitElement {
  static override properties = {
    search: { type: String },
    active: { attribute: false },
  };

  declare search: string | undefined;
  /** The route can temporarily hide the verified session's work while checking access. */
  declare active: boolean;

  private session: Session | null = null;
  private readonly idPrefix = uniqueId("filament-import");
  private readonly narrow = new NarrowViewport(this);
  private readonly flow = new ImportFlow(this, () => this.isConnected && this.canImport());
  private readonly places = new ResourceController<Awaited<ReturnType<typeof getPlaces>>>(this);
  private placesBound = false;
  private step: Step = 1;
  private filter: FilamentView["filter"] = null;
  private showingAll = false;
  private showingHere = false;
  private readonly renaming = new Set<string>();

  constructor() {
    super();
    this.active = true;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const runtime = runtimeFor(this.ownerDocument);
    const changed = this.session !== runtime.session;
    if (changed) {
      this.session = runtime.session;
      this.flow.reset();
      this.setStep(1);
    }
    const bindPlaces = this.active && this.step === 3 && this.canImport();
    if (bindPlaces !== this.placesBound || (bindPlaces && changed)) {
      this.placesBound = bindPlaces;
      this.places.use(bindPlaces ? runtime : undefined, bindPlaces ? storagePlaces : undefined);
    }
  }

  protected override updated() {
    if (!this.active || !this.canImport()) return;
    syncSelections(this);
    const { state } = this.flow;
    if (state.status === "review" && state.commit.status === "saved") {
      if (currentPlace().path === "/filament/import") navigate(MY_SPOOLS);
      return;
    }
    const heading = this.querySelector("h1");
    if (heading) focusArrival(heading);
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.session = null;
    this.setStep(1);
    this.placesBound = false;
    this.places.use(undefined, undefined);
  }

  protected override render() {
    if (!runtimeFor(this.ownerDocument).apiBase("filament")) {
      return html`<p role="status" aria-label="Filament not installed">Filament is not installed.</p>`;
    }
    if (!this.canImport())
      return html`
      <p role="status" aria-label="Import access required"><a href=${signInHere()}>Sign in</a> to change filament inventory.</p>`;
    const { state, notice, file } = this.flow;
    const preview = state.status === "review" ? state.preview : null;
    const back = mySpoolsAddress();
    const narrow = this.narrow.value;
    return html`
      <div class="filament-import-body" ?hidden=${!this.active}>
        ${link(back, "← My spools", { className: "filament-import-back" })}
        <header class="filament-header">
          <h1 tabindex="-1">Import spools</h1>
          <p>${introOf(this.step, file?.name ?? "", preview)}</p>
        </header>
        ${narrow ? sections() : nothing}
        ${steps(this.step, narrow)}
        ${this.body()}
        ${narrow && this.step === 4 ? html`<p class="quiet">No changes have been made yet.</p>` : nothing}
        ${notice ? banner(notice.text, notice.code) : nothing}
        ${this.actions(back)}
      </div>`;
  }

  private canImport() {
    return (
      this.session !== null &&
      this.session.access.role !== "guest" &&
      runtimeFor(this.ownerDocument).session === this.session
    );
  }

  private setStep(step: Step) {
    this.step = step;
    this.filter = null;
    this.showingAll = false;
    this.showingHere = false;
    this.renaming.clear();
    this.requestUpdate();
  }

  private go(step: Step) {
    this.setStep(step);
    this.querySelector("h1")?.focus();
  }

  private body() {
    if (this.step === 1) return fileStep(this.flow, this.idPrefix);
    const { state, change } = this.flow;
    if (state.status !== "review") return nothing;
    const { preview, draft } = state;
    if (this.step === 2) return this.filaments(preview, draft);
    if (this.step === 3) {
      return placesStep(
        preview,
        draft,
        change,
        this.storage(),
        {
          names: this.renaming,
          start: (name) => {
            this.renaming.add(name);
            this.requestUpdate();
          },
        },
        this.idPrefix,
      );
    }
    return checkStep(
      preview,
      draft,
      change,
      () => {
        this.showingHere = true;
        this.requestUpdate();
      },
      this.showingHere,
      this.idPrefix,
    );
  }

  private filaments(preview: Preview, draft: Draft) {
    return filamentsStep(
      preview,
      draft,
      this.flow.change,
      {
        filter: this.filter,
        all: this.showingAll,
        select: (filter) => {
          this.filter = filter;
          this.requestUpdate();
        },
        showAll: () => {
          this.showingAll = true;
          this.requestUpdate();
        },
      },
      this.idPrefix,
    );
  }

  private storage(): Storage {
    const { value, error } = readValue(this.places.value);
    const loaded = value ? "ready" : "loading";
    const failed = value ? "stale" : "failed";
    return {
      places: (value?.places ?? []).filter((place) => ["shelf", "cabinet", "dryer"].includes(place.kind)),
      status: error ? failed : loaded,
      retry: () => this.places.retry(),
    };
  }

  private actions(back: string) {
    const { state } = this.flow;
    const ready = state.status === "review";
    const saving = ready && state.commit.status === "saving";
    const saved = ready && state.commit.status === "saved";
    return html`
      <div class="filament-import-actions">
        ${
          this.step === 1
            ? link(back, "Cancel", { className: "pill secondary" })
            : html`
          <button type="button" class="pill secondary filament-inventory-pill" @click=${this.back}>Back</button>`
        }
        <button type="button" class="pill primary filament-inventory-pill" ?disabled=${!ready || saving || saved} @click=${this.next}>
          ${nextLabels[this.step - 1] ?? (saving ? "Importing…" : `Import ${ready ? counted(importing(state.preview, state.draft), "spool", "spools") : "spools"}`)}
        </button>
      </div>`;
  }

  private back() {
    if (this.step === 4) this.go(3);
    else if (this.step === 3) this.go(2);
    else if (this.step === 2) this.go(1);
  }

  private next() {
    if (!this.active || !this.canImport() || this.flow.state.status !== "review") return;
    if (this.step === 1) this.go(2);
    else if (this.step === 2) this.go(3);
    else if (this.step === 3) this.go(4);
    else void this.flow.commit();
  }
}

export { FilamentImport as element };
