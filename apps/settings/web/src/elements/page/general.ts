import { html, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import "../../sections/ai-providers/section";
import "../../sections/home-assistant/section";
import "../../sections/network/network";
import "../../sections/network/network.css";
import "../../sections/people/people";
import "../../sections/people/people.css";
import "../../sections/sign-in/sign-in";
import "../../sections/sign-in/sign-in.css";
import "./appearance";
import "./placement";

export function contributes({ installed }: Pick<SectionContext, "installed">, owner: string, tag: string) {
  return installed.some(({ id, settingsSections }) => id === owner && settingsSections.includes(tag));
}

export function placement(context: SectionContext, owner: string, tag: string, preload = false) {
  if (!contributes(context, owner, tag)) return nothing;
  return html`<settings-placement .owner=${owner} .tag=${tag} .settings=${context} .preload=${preload}></settings-placement>`;
}

export function general(context: SectionContext, privateAccounts: HTMLElement | undefined) {
  const ingress = Boolean(context.ingressPath);
  const admin = context.session.access.role === "admin";
  const localAdmin = !ingress && admin;
  return html`
    <div class="settings-page-columns">
      ${identity(context, ingress, localAdmin)}
      ${integrations(context, admin || ingress)}
      ${privateAccounts ?? nothing}
      ${network(context, localAdmin)}
    </div>
    ${roleNote(context, ingress || admin)}
  `;
}

function identity(context: SectionContext, ingress: boolean, localAdmin: boolean) {
  return html`
    ${localAdmin ? html`<settings-sign-in .settings=${context}></settings-sign-in>` : nothing}
    <settings-appearance></settings-appearance>
    ${ingress ? nothing : html`<settings-people .settings=${context}></settings-people>`}
  `;
}

function integrations(context: SectionContext, showClimate: boolean) {
  return html`
    ${
      context.climate && showClimate
        ? html`<settings-home-assistant .settings=${context}></settings-home-assistant>`
        : nothing
    }
    ${context.invoiceAi ? html`<settings-ai-providers .settings=${context}></settings-ai-providers>` : nothing}
  `;
}

function network(context: SectionContext, localAdmin: boolean) {
  const filament = context.installed.some(({ id }) => id === "filament");
  return localAdmin && filament ? html`<settings-network .settings=${context}></settings-network>` : nothing;
}

function roleNote(context: SectionContext, managesSignIn: boolean) {
  if (!context.standaloneFilament || managesSignIn) return nothing;
  return html`<p class="quiet">
    Sign-in, people and network are set up by a Filament Admin. Your own devices and recovery codes are yours to
    manage here.
  </p>`;
}
