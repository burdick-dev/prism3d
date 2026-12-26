import { html, nothing } from "lit";

let nextQuestion = 0;

/** Only activation requests a panel. Focus, including a keyboard pass through a dense list, never does. */
export function learnMore(entry: string, label = "Learn more") {
  return html`<button type="button" class="help-learn link-chip" @click=${(event: MouseEvent) => {
    const trigger = event.currentTarget;
    if (!(trigger instanceof HTMLElement)) return;
    const popover = trigger.closest<HTMLElement>(".help-description");
    const returnTo = popover?.previousElementSibling ?? trigger;
    popover?.hidePopover();
    returnTo.dispatchEvent(new CustomEvent("learn-more", { bubbles: true, detail: entry }));
  }}>${label}</button>`;
}

/** The native auto popover handles click, tap, keyboard, light dismissal and mutual exclusion.
 * Keep the optional interactive action outside the tooltip's descriptive text. */
export function settingHelp(name: string, description: string, entry?: string) {
  const id = `help-description-${name.toLowerCase().replace(/\s+/g, "-")}-${++nextQuestion}`;
  return html`<span class="help-question">
    <button class="help-question-button" type="button" aria-label=${`Help for ${name}`}
      popovertarget=${id} aria-describedby=${`${id}-text`}>?</button>
    <span class="help-description" id=${id} popover="auto">
      <span role="tooltip" id=${`${id}-text`}>
        <strong class="help-setting-name">${name}</strong>${description}
      </span>
      ${entry ? learnMore(entry) : nothing}
    </span>
  </span>`;
}
