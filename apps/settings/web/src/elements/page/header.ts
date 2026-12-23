import { html, nothing } from "lit";
import { type Category, categories, categoryHref } from "./address";

export function categoryUnavailable(label: string | undefined) {
  return label
    ? html`<p class="settings-page-unavailable" role="status">${label} settings are not available here.</p>`
    : nothing;
}

export function settingsHeader(ingressPath: string, active: Category, visible: ReadonlySet<Category>) {
  return html`
    <header class="heading settings-page-header">
      <div><h1 class="settings-page-title">Settings</h1></div>
      ${
        ingressPath
          ? nothing
          : html`<form action="/logout" method="post">
              <button type="submit" class="secondary">Sign out</button>
            </form>`
      }
    </header>
    <nav class="settings-page-categories" aria-label="Settings categories">
      ${categories.map(({ id, label }) =>
        visible.has(id)
          ? html`<a class="settings-page-category" href=${categoryHref(ingressPath, id)}
              aria-current=${active === id ? "page" : nothing}>${label}</a>`
          : nothing,
      )}
    </nav>
  `;
}
