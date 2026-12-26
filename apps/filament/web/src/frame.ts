import { html, nothing } from "lit";
import { appPath } from "./app-path";
import { catalogAddress, mySpoolsAddress } from "./data/remembered-search";
import { access, capabilities } from "./host";
import { link } from "./link";

export const stockChange = (content: unknown) => (access().role === "guest" ? nothing : content);
export const withPrinters = (content: unknown) => (capabilities().printers ? content : nothing);
export const productName = () => (capabilities().product === "filament" ? "Filament by Prism3D" : "Prism3D");

export function sections(current?: string) {
  const destinations = [
    { label: "My spools", href: mySpoolsAddress() },
    { label: "Catalog", href: catalogAddress() },
    { label: "Places", href: "/filament/places" },
  ];
  return html`<nav class="sections filament-inventory-sections" aria-label="Filament">
    ${destinations.map(({ label, href }) =>
      link(label === current ? appPath() + window.location.search : href, label, {
        className: "chip filament-inventory-chip",
        current: label === current ? "page" : undefined,
      }),
    )}
  </nav>`;
}

const address = /(https?:\/\/[^\s)]*[^\s).,])/;

export function attribution(text: string | null) {
  if (!text) return nothing;
  const parts = text.split(address);
  return html`<footer class="attribution filament-inventory-attribution"><p>${parts.map((part, index) =>
    index % 2
      ? html`<a class="external-link" href=${part} rel="noreferrer" target="_blank">${part} <span aria-hidden="true">↗</span></a>`
      : part,
  )}</p></footer>`;
}
