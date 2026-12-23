import { html, nothing, type TemplateResult } from "lit";
import { repeat } from "lit/directives/repeat.js";

export type PickerItem = { id: string; title: string; detail?: string; art?: TemplateResult };
type Options = {
  id: string;
  label: string;
  name?: string;
  hint?: string;
  items: readonly PickerItem[];
  value?: string | undefined;
  disabled?: boolean;
  choose(id: string): void;
};

/** A select-only listbox; focus stays on the field while its active option is announced. */
export class Picker {
  private cursor: number | undefined;

  constructor(private readonly update: () => void) {}

  reset() {
    this.cursor = undefined;
  }

  private show(index: number) {
    this.cursor = index;
    this.update();
  }

  private close() {
    if (this.cursor === undefined) return;
    this.reset();
    this.update();
  }

  private pick(options: Options, at: number, button: HTMLElement | null) {
    const item = options.items[at];
    if (item) options.choose(item.id);
    this.close();
    button?.focus();
  }

  private key(event: KeyboardEvent, options: Options, current: number) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const { length } = options.items;
      const step = event.key === "ArrowDown" ? 1 : -1;
      this.show(this.cursor === undefined ? current : (this.cursor + step + length) % length);
    } else if (this.cursor !== undefined) {
      if (event.key === "Escape") {
        event.stopPropagation();
        event.preventDefault();
        this.close();
      } else if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        this.pick(options, this.cursor, event.currentTarget instanceof HTMLElement ? event.currentTarget : null);
      }
    }
  }

  render(options: Options) {
    const { id, name, label, hint, items, value, disabled } = options;
    const current = Math.max(
      0,
      items.findIndex((item) => item.id === value),
    );
    const item = items[current];
    if (!item) return nothing;
    const cursor = this.cursor === undefined ? undefined : Math.min(items.length - 1, this.cursor);
    const open = cursor !== undefined && !disabled;
    const optionId = (at: number) => `${id}-option-${at}`;
    return html`<div class="printers-editor-picker" @focusout=${(event: FocusEvent) => {
      const { currentTarget, relatedTarget } = event;
      if (
        currentTarget instanceof HTMLElement &&
        !currentTarget.contains(relatedTarget instanceof Node ? relatedTarget : null)
      )
        this.close();
    }}>
      <span id=${`${id}-label`}>${label}</span>
      ${name ? html`<input type="hidden" name=${name} value=${item.id}>` : nothing}
      <button type="button" role="combobox" class="printers-editor-pick" id=${id}
        aria-labelledby=${`${id}-label`} aria-haspopup="listbox" aria-expanded=${open ? "true" : "false"}
        aria-controls=${open ? `${id}-list` : nothing} aria-describedby=${hint ? `${id}-hint` : nothing}
        aria-activedescendant=${open ? optionId(cursor) : nothing} ?disabled=${disabled}
        @click=${() => (open ? this.close() : this.show(current))}
        @keydown=${(event: KeyboardEvent) => this.key(event, options, current)}>
        ${item.art}<span class="printers-editor-picker-caption">${item.title}</span>
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M4 6l4 4 4-4" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"></path>
        </svg>
      </button>
      ${
        open
          ? html`<div id=${`${id}-list`} role="listbox" aria-labelledby=${`${id}-label`} class="printers-editor-pick-list">
        ${repeat(
          items,
          (option) => option.id,
          (option, at) => html`<div role="option" id=${optionId(at)}
          class=${`printers-editor-option${cursor === at ? " pe-cursor" : ""}`}
          aria-selected=${option.id === item.id ? "true" : "false"} @mousedown=${(event: MouseEvent) => event.preventDefault()}
          @click=${(event: MouseEvent) => {
            const target = event.currentTarget;
            this.pick(options, at, target instanceof HTMLElement ? target.ownerDocument.getElementById(id) : null);
          }}>
          ${option.art}<span><strong>${option.title}</strong>${option.detail ? html`<small>${option.detail}</small>` : nothing}</span>
        </div>`,
        )}
      </div>`
          : nothing
      }
      ${hint ? html`<span class="printers-editor-hint" id=${`${id}-hint`}>${hint}</span>` : nothing}
    </div>`;
  }
}
