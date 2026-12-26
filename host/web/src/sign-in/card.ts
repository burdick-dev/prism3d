import { html, nothing } from "lit";
import { signInError } from "./flow";

const products = {
  workshop: { name: "Prism3D", installation: "this workshop", admin: "the workshop Admin" },
  filament: { name: "Filament by Prism3D", installation: "Filament", admin: "a Filament Admin" },
};

export type Product = keyof typeof products;

export function intro(product: Product, setup: boolean, passkeys: boolean, next: string) {
  const { name, installation, admin } = products[product];
  const how = passkeys ? "make a passkey on this device" : "sign in with an account you have";
  const destination = product === "workshop" ? profileDestination(next) : null;
  return html`
    <p class="brand-name">${name}</p>
    <h1>${setup ? `Set up ${installation}` : "Sign in"}</h1>
    <p>
      ${
        setup
          ? `Enter the setup code printed in the server's log, choose the name people here will see, and ${how}. This first profile becomes ${admin}.`
          : `Use ${passkeys ? "a passkey or " : ""}an account ${installation} already accepts. ${name} does not keep a password.`
      }
    </p>
    ${
      destination
        ? html`<p>${destination} requires sign-in, even when the rest of the workshop is open. <a class="link-chip" href="/">Back to workshop</a></p>`
        : nothing
    }
  `;
}

/** This names the protected destination, but does not rewrite the original return path. */
function profileDestination(next: string) {
  const path = (next.split(/[?#]/, 1)[0] ?? "").replace(/\/+$/, "");
  if (/^(?:\/projects)?\/workspace(?:\/|$)/.test(path)) return "Workspace";
  if (path === "/projects" || path === "/projects/discover" || /^(?:\/projects)?\/library(?:\/|$)/.test(path))
    return "Library";
  return null;
}

export function atAnotherAddress(product: Product, there: string) {
  const standalone = product === "filament";
  const address = new URL(there).host;
  return html`
    <p class="brand-name">${products[product].name}</p>
    <h1>Open ${standalone ? "Filament" : "the workshop"} at ${address}</h1>
    <p>
      ${standalone ? "Filament" : "This workshop"} signs people in at ${address}, and a passkey made there works only
      there. This page was opened at ${window.location.host}.
    </p>
    <div class="continues">
      <a class="continue primary" href=${there}>Go to ${address}</a>
    </div>
  `;
}

export function problem(code: string | null) {
  if (code === null) return nothing;
  const message = signInError(code);
  return message ? html`<p class="banner" role="alert" data-error=${code}>${message}</p>` : nothing;
}
