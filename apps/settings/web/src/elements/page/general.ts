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
  const localAdmin = admin && !ingress;
  const filament = context.installed.some(({ id }) => id === "filament");
  return html`
    <div class="settings-page-columns">
      ${localAdmin ? html`<settings-sign-in .settings=${context}></settings-sign-in>` : nothing}
      <settings-appearance></settings-appearance>
      ${!ingress ? html`<settings-people .settings=${context}></settings-people>` : nothing}
      ${
        context.climate && (admin || ingress)
          ? html`<settings-home-assistant .settings=${context}></settings-home-assistant>`
          : nothing
      }
      ${context.invoiceAi ? html`<settings-ai-providers .settings=${context}></settings-ai-providers>` : nothing}
      ${privateAccounts ?? nothing}
      ${localAdmin && filament ? html`<settings-network .settings=${context}></settings-network>` : nothing}
    </div>
    ${
      context.standaloneFilament && !ingress && !admin
        ? html`<p class="quiet">
          Sign-in, people and network are set up by a Filament Admin. Your own devices and recovery codes are yours to
          manage here.
        </p>`
        : nothing
    }
  `;
}
