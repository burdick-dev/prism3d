import { html, render } from "lit";
import type { FailureStatus } from "../release-access";

const ingressFailures = {
  401: {
    heading: "Filament can't tell who you are",
    message:
      "Filament uses your Home Assistant account. Your Home Assistant session has ended, or this request arrived without your account, so nothing is shown. Open Filament from the Home Assistant sidebar again. There is no separate Filament sign-in in this app.",
  },
  403: {
    heading: "You don't have access to Filament",
    message:
      "Home Assistant signed you in, but your account isn't allowed to open Filament. Ask a Home Assistant administrator to give you access. There is no separate Filament sign-in in this app.",
  },
  503: {
    heading: "Filament can't check your access right now",
    message:
      "Home Assistant didn't answer when Filament checked your account, so nothing is shown. This usually clears up on its own. Try again in a moment.",
  },
};

export function showAccessFailure(
  outlet: HTMLElement,
  status: FailureStatus,
  retry: () => void,
  ingress: boolean,
): void {
  if (!ingress) {
    render(
      html`<p role="alert">Could not verify workshop access. <button type="button" @click=${retry}>Retry</button></p>`,
      outlet,
    );
    return;
  }
  const { heading, message } = ingressFailures[status];
  render(
    html`<header><h1>Filament</h1></header>
      <section class="card" role="alert">
        <h2 style="font: var(--type-card-title)">${heading}</h2>
        <p class="quiet" style="font: var(--type-body)">${message}</p>
        ${
          status !== 403
            ? html`<div class="actions"><button type="button" class="link" @click=${retry}>Try again</button></div>`
            : ""
        }
      </section>`,
    outlet,
  );
}
