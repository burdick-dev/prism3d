import { html, nothing } from "lit";
import type { Erratum } from "../data/catalog";
import { type HeldBack, type Note, ofSheet, stated, why } from "../data/errata";
import { propertyName } from "./measurements";

const says = (erratum: Erratum) => (erratum.quote ? `The sheet says “${erratum.quote}”. ` : "");

/** Each mark links to the corresponding note. Instance-specific anchors keep the notes local. */
export function marks(notes: readonly Note[] | undefined, scope: string, id: string, cell: string) {
  if (!notes?.length) return nothing;
  return html`<sup class=${`erratum-marks ${scope}-erratum-marks`}>
    ${notes.map(({ number, erratum }, index) => {
      const tip = `${id}-tip-${number}-${cell}`;
      const visible = (event: Event, open: boolean) => {
        if (event.currentTarget instanceof HTMLElement) {
          event.currentTarget.querySelector('[role="tooltip"]')?.toggleAttribute("data-open", open);
        }
      };
      return html`${index > 0 ? "," : nothing}<span class=${`erratum ${scope}-erratum`}
        @mouseenter=${(event: Event) => visible(event, true)}
        @mouseleave=${(event: Event) => visible(event, false)}
        @focusin=${(event: Event) => visible(event, true)}
        @focusout=${(event: Event) => visible(event, false)}>
        <a class=${`${scope}-erratum-link`} href=${`#${id}-note-${number}`} aria-describedby=${tip}>${number}</a>
        <span role="tooltip" id=${tip} class=${`erratum-tip ${scope}-erratum-tip`}>
          <strong class=${`${scope}-erratum-heading`}>Held back: ${stated(erratum, propertyName)}</strong>
          <span>${says(erratum)}${why(erratum)}</span>
        </span>
      </span>`;
    })}
  </sup>`;
}

const openSheet = (url: string, scope: string) =>
  html`<a class=${`${scope}-erratum-link`} href=${url} rel="noreferrer" target="_blank">Open the sheet ↗</a>`;

export function heldBackList(held: HeldBack, scope: string, id: string) {
  if (!held.notes.length && !held.unplaced.length) return nothing;
  return html`<div class=${`held-back ${scope}-held-back`}>
    <h3 class=${`${scope}-held-back-title`}>Held back from the sheet</h3>
    ${
      held.notes.length
        ? html`<ol class=${`${scope}-held-back-list`}>
      ${held.notes.map(
        ({
          number,
          erratum,
        }) => html`<li id=${`${id}-note-${number}`} class=${`${scope}-held-back-item`} value=${number}>
        ${stated(erratum, propertyName)}: ${says(erratum)}${why(erratum)} ${openSheet(erratum.url, scope)}
      </li>`,
      )}
    </ol>`
        : nothing
    }
    ${
      held.unplaced.length
        ? html`<ul class=${`${scope}-held-back-list`}>
      ${held.unplaced.map(
        (erratum) => html`<li>${ofSheet(erratum) ? nothing : "Not placed: "}
        ${says(erratum)}${why(erratum)} ${openSheet(erratum.url, scope)}</li>`,
      )}
    </ul>`
        : nothing
    }
  </div>`;
}
