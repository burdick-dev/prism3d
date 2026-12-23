import { runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { Start } from "../../add-spool/custom-form";
import { catalogIntro, customIntro, type Draft, editor, slotNotice, startDraft } from "../../add-spool/editor";
import { FilamentCombobox } from "../../add-spool/filament-combobox";
import type { Form } from "../../add-spool/form";
import { AddReads, type AddSource, sourceOf, startOf } from "../../add-spool/reads";
import { saveSpool } from "../../add-spool/save";
import {
  type CustomForm,
  catalogForm,
  catalogHeader,
  catalogWait,
  type FormScreen,
  readsError,
} from "../../add-spool/screens";
import { SlotChoice } from "../../add-spool/slot";
import { chooseStart, startFrom } from "../../add-spool/start";
import { focusArrival } from "../../data/location";
import { slotName, tagOfSlot } from "../../data/rfid-tags";
import { access, capabilities } from "../../host";
import { linkRfidTagDialog } from "../../spool-page/link-rfid-tag";
import { banner, NarrowViewport, uniqueId } from "../../ui";
import "./add-spool.css";

class AddSpool extends LitElement {
  static override properties = { search: { type: String } };

  declare search: string;
  private readonly narrow = new NarrowViewport(this);
  private readonly reads = new AddReads(this);
  private readonly combo = new FilamentCombobox(this);
  private readonly radioName = uniqueId("add-start");
  private start: Start = { kind: "filament", id: "" };
  private draft: Draft | null = null;
  private pickingTag = false;
  private readonly slotChoice = new SlotChoice(this);
  private session: Session | null = null;
  private screen: FormScreen | null = null;
  private customMode = false;
  private visit = Symbol();

  constructor() {
    super();
    this.search = "";
  }

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.resetDraft();
    this.slotChoice.reset();
    super.disconnectedCallback();
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    const runtime = runtimeFor(this.ownerDocument);
    const source = sourceOf(this.search, capabilities().printers);
    if (changes.has("search") || this.session !== runtime.session) {
      this.session = runtime.session;
      this.start = startOf(source);
      this.customMode = source.kind === "custom";
      this.slotChoice.reset();
      this.resetDraft();
    }
    this.reads.update(runtime, this.customMode ? { ...source, kind: "custom" } : source, this.start);
    this.customMode ||= this.isCustomLike(source);
    this.screen = this.screenOf(source);
    if (this.screen && this.draft?.key !== this.screen.key) this.draft = startDraft(this.screen);
  }

  protected override updated() {
    const heading = this.querySelector("h1");
    if (heading) focusArrival(heading);
  }

  protected override render() {
    if (!runtimeFor(this.ownerDocument).apiBase("filament"))
      return html`<p role="status">Filament is not installed.</p>`;
    const source = sourceOf(this.search, capabilities(this.ownerDocument).printers);
    if (!this.session || access(this.ownerDocument).role === "guest")
      return html`<p role="status">You cannot add spools.</p>`;
    if (source.kind === "choose") return chooseStart();
    if (this.customMode) return this.custom();
    if (this.screen?.kind !== "catalog") return catalogWait(source, this.reads);
    return this.catalog(source, this.screen);
  }

  private isCustomLike(source: AddSource) {
    const spool = this.reads.spool.data.value;
    return Boolean(source.kind === "like" && spool && (spool.custom || !spool.filament?.id || !spool.color?.id));
  }

  private screenOf(source: AddSource): FormScreen | null {
    if (!this.customMode) return catalogForm(source, this.reads);
    const start = this.start;
    const like = source.params.get("like")?.trim().toUpperCase() ?? null;
    const custom = this.reads.customStart(start, like);
    if (!custom) return null;
    return {
      kind: "custom",
      key: JSON.stringify(start),
      initial: custom.form,
      values: custom.values,
      source: custom.source,
      start,
    };
  }

  private resetDraft() {
    this.visit = Symbol();
    this.draft = null;
    this.pickingTag = false;
    this.combo.reset();
  }

  private selectStart = (start: Start) => {
    const changedKind = start.kind !== this.start.kind;
    this.visit = Symbol();
    this.start = start;
    this.draft = null;
    if (changedKind) this.combo.reset();
    this.requestUpdate();
  };

  private changeDraft = (change: (draft: Draft) => Draft) => {
    if (!this.draft || this.draft.save.kind === "sending") return;
    this.draft = change(this.draft);
    this.requestUpdate();
  };

  private custom() {
    const source = sourceOf(this.search, capabilities().printers);
    const shelf = this.reads.shelf.data;
    const screen = this.screen?.kind === "custom" ? this.screen : null;
    const start = startFrom({
      start: this.start,
      name: this.start.kind === "filament" ? (screen?.source ?? null) : null,
      onStart: this.selectStart,
      shelf: shelf.value,
      shelfError: shelf.error,
      combo: this.combo,
      radioName: this.radioName,
    });
    const error = readsError(source, this.reads);
    const missing = this.reads.filament.missing || this.reads.spoolFailed;
    const choices = html`${start}${error}${
      missing ? banner("That is no longer there. Choose another to start from.", "start-missing") : nothing
    }`;
    return screen && this.draft
      ? this.customEditor(screen, choices)
      : html`<div class="filament-add-spool-form">
      ${customIntro()}
      <div class="filament-add-spool-columns"><div class="filament-add-spool-main">${choices}</div></div>
    </div>`;
  }

  private customEditor(screen: CustomForm, start: ReturnType<typeof html>) {
    if (!this.draft) return nothing;
    return editor(screen, {
      draft: this.draft,
      onDraft: this.changeDraft,
      intro: customIntro(),
      startFrom: start,
      notice: this.failure(),
      onSave: (print) => void this.save(screen, print),
      held: false,
      narrow: this.narrow.value,
    });
  }

  private catalog(source: AddSource, screen: Extract<FormScreen, { kind: "catalog" }>) {
    const draft = this.draft;
    if (!draft) return nothing;
    const slot = screen.slot;
    const held = Boolean(slot && (!slot.untagged || slot.error || this.slotChoice.asking(screen)));
    return html`${editor(screen, {
      draft,
      onDraft: this.changeDraft,
      intro: catalogIntro(screen, catalogHeader(source), this.narrow.value),
      notice: html`${readsError(source, this.reads)}${slotNotice(slot)}${this.failure()}`,
      held,
      narrow: this.narrow.value,
      onSave: (print) => {
        if (!held) void this.save(screen, print);
      },
      ...(slot ? {} : { onPickTag: () => this.setPickingTag(true) }),
    })}
    ${this.slotChoice.view(screen, draft.form.rfid, this.currentVisit())}
    ${
      this.pickingTag
        ? linkRfidTagDialog({
            scope: "filament-add-spool",
            onClose: () => this.setPickingTag(false),
            onLink: async (slot) => {
              this.useTag({ rfid: tagOfSlot(slot), pickedSlot: slotName(slot.place, slot.position), count: "1" });
              return null;
            },
          })
        : nothing
    }`;
  }

  private failure() {
    const save = this.draft?.save;
    return html`${save?.kind === "refused" ? banner(save.error, save.field ? `invalid-${save.field}` : "add-refused") : nothing}`;
  }

  private useTag(update: Partial<Form>) {
    this.changeDraft((draft) => ({ ...draft, form: { ...draft.form, ...update } }));
    this.setPickingTag(false);
  }

  private setPickingTag(picking: boolean) {
    this.pickingTag = picking;
    this.requestUpdate();
  }

  private save(screen: FormScreen, print: boolean) {
    const draft = this.draft;
    if (!draft) return;
    return saveSpool({
      screen,
      draft,
      print,
      current: this.currentVisit(),
      setDraft: (next) => {
        this.draft = next;
        this.requestUpdate();
      },
    });
  }

  private currentVisit() {
    const { session, search, visit } = this;
    return () =>
      this.isConnected &&
      this.search === search &&
      this.visit === visit &&
      runtimeFor(this.ownerDocument).session === session;
  }
}

export { AddSpool as element };
