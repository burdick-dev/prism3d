import { html, nothing, type TemplateResult } from "lit";
import { stalePlacement } from "../data/placement-review";
import { banner } from "../ui";
import { field, filamentCard, sizeCard, tagsCard, thisSpoolCard } from "./cards";
import { customPreview, MAIN, MORE, resultsOf, sizedOf, textsOf } from "./custom-form";
import { amount, type Checked, type Form } from "./form";
import { newLabel } from "./label";
import { type CatalogForm, type CustomForm, catalogBack, type FormScreen } from "./screens";

export type Draft = {
  key: string;
  form: Form;
  typed: Record<string, string>;
  details: "closed" | "some" | "all";
  save:
    | { kind: "idle" }
    | { kind: "sending" }
    | { kind: "refused"; error: string; field?: keyof Form | undefined; code?: typeof stalePlacement | undefined };
};

export function startDraft(screen: FormScreen): Draft {
  return {
    key: screen.key,
    form: screen.initial,
    typed: screen.kind === "custom" ? textsOf(screen.values) : {},
    details: "closed",
    save: { kind: "idle" },
  };
}

type Options = {
  draft: Draft;
  onDraft: (change: (draft: Draft) => Draft) => void;
  intro: TemplateResult;
  startFrom?: TemplateResult;
  notice: TemplateResult;
  onSave: (print: boolean) => void;
  onPickTag?: () => void;
  narrow: boolean;
  held: boolean;
};

export function editor(screen: FormScreen, options: Options) {
  const { draft, intro, notice, held, onSave } = options;
  const disabled =
    held || draft.save.kind === "sending" || (draft.save.kind === "refused" && draft.save.code === stalePlacement);
  const label =
    screen.kind === "custom"
      ? { custom: customPreview(screen.values, draft.typed, screen.start) }
      : { color: screen.color.id, like: draft.form.like };
  const submit = (event: Event) => {
    event.preventDefault();
    onSave(false);
  };
  return html`<form class="filament-add-spool-form add-spool" novalidate @submit=${submit}>
    ${intro}
    <div class="filament-add-spool-columns">
      <div class="filament-add-spool-main">${fields(screen, options)}</div>
      <div class="filament-add-spool-side">
        ${newLabel(label, amount(draft.form.starting, "g"), draft.form.place)}
        ${notice}
        <button type="button" class="pill primary filament-inventory-pill filament-add-spool-save" ?disabled=${disabled}
          @click=${() => onSave(true)}>${draft.save.kind === "sending" ? "Saving…" : "Save and print label"}</button>
        <button type="submit" class="pill secondary filament-inventory-pill filament-add-spool-save" ?disabled=${disabled}>Save</button>
      </div>
    </div>
  </form>`;
}

function fields(screen: FormScreen, { draft, onDraft, onPickTag, narrow, startFrom }: Options) {
  const edit = {
    form: draft.form,
    setForm: (change: (form: Form) => Form) => onDraft((current) => ({ ...current, form: change(current.form) })),
    invalid: draft.save.kind === "refused" ? draft.save.field : undefined,
  };
  if (screen.kind === "custom") {
    return html`${startFrom}${valuesCard(screen, draft, onDraft)}
      ${sizeCard({ color: sizedOf(screen.values), source: screen.source, ...edit })}
      ${thisSpoolCard(edit)}${tagsCard(edit)}`;
  }
  return html`${filamentCard(screen.filament, screen.color, screen.slot?.change)}
    ${sizeCard({ color: screen.color, ...edit })}
    ${thisSpoolCard(edit, screen.slot?.place)}
    ${narrow ? nothing : tagsCard(edit, onPickTag)}`;
}

export function catalogIntro(screen: CatalogForm, back: TemplateResult, narrow: boolean) {
  const { filament, color, slot } = screen;
  const name = `${filament.brand.name} ${filament.name} in ${color.name}`;
  const intro = slot
    ? `${name}, read from ${slot.description}. Add the price and seller, then save.`
    : `${name}, from the Open Filament Database.`;
  return html`${back}<header class="filament-header">
    <h1 tabindex="-1">Add a spool</h1>
    ${narrow ? nothing : html`<p>${intro}</p>`}
  </header>`;
}

export const customIntro = () => html`${catalogBack()}<header class="filament-header">
  <h1 tabindex="-1">Add a custom spool</h1>
  <p>A spool the catalog doesn’t have. Start from a catalog filament and set its color, or start blank.</p>
</header>`;

export function slotNotice(slot: CatalogForm["slot"]) {
  return html`${
    slot?.error
      ? banner("Your spools without an RFID tag could not be read. Reload the page to try again.", "untagged-unread")
      : nothing
  }${slot?.placed ? html`<p>Saving moves spool ${slot.placed} to Holding.</p>` : nothing}`;
}

const FIRST_RESULTS = 2;

function valuesCard(screen: CustomForm, draft: Draft, onDraft: Options["onDraft"]) {
  const results = resultsOf(screen.values);
  const more = draft.details !== "closed";
  const shown = draft.details === "all" ? results : results.slice(0, FIRST_RESULTS);
  const input = (each: (typeof MAIN)[number]) =>
    field(each.label, {
      value: draft.typed[each.key] ?? "",
      ...(each.key === "color.transmission_distance" ? { placeholder: "Optional" } : {}),
      onInput: (text) => onDraft((current) => ({ ...current, typed: { ...current.typed, [each.key]: text } })),
    });
  return html`<section class="filament-add-spool-card" aria-label="Filament and color">
    <h2 class="filament-add-spool-title">Filament and color</h2>
    <div class="filament-add-spool-fields">${MAIN.map(input)}</div>
    <button type="button" class="filament-add-spool-more" aria-expanded=${more}
      @click=${() => onDraft((current) => ({ ...current, details: more ? "closed" : "some" }))}>
      More details ${more ? "▾" : "▸"} <small class="filament-add-spool-hint">Temperatures, drying, density and data sheet values</small>
    </button>
    ${more ? html`<div class="filament-add-spool-fields">${[...MORE, ...shown].map(input)}</div>` : nothing}
    ${
      more && results.length > shown.length
        ? html`<button type="button" class="filament-add-spool-text-link" @click=${() => onDraft((current) => ({ ...current, details: "all" }))}>Show all ${results.length} ▸</button>`
        : nothing
    }
  </section>`;
}

export function refused(
  draft: Draft,
  failure: Extract<Checked, { ok: false }> & { code?: typeof stalePlacement },
): Draft {
  return { ...draft, save: { kind: "refused", error: failure.error, field: failure.field, code: failure.code } };
}

export function saveNotice(draft: Draft) {
  const { save } = draft;
  return save.kind === "refused"
    ? banner(save.error, save.field ? `invalid-${save.field}` : (save.code ?? "add-refused"))
    : nothing;
}
