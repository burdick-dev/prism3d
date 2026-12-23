import { ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { counted } from "../data/format";
import { colorText, getSuggestions, type Suggestion } from "../data/linking";
import { keys, readValue, resource } from "../data/query";
import { codesText } from "../data/spool-names";
import { linkDialog } from "../spool-page/link-dialog";
import { nowInCatalog } from "../spool-page/now-in-catalog";

const SCOPE = "filament-my-spools";
const suggestions = resource(keys.suggestions, getSuggestions);

class SuggestedLinks extends LitElement {
  private readonly suggestions = new ResourceController<Suggestion[]>(this);
  private session: Session | null = null;
  private opened: Suggestion | undefined;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const runtime = runtimeFor(this.ownerDocument);
    if (!this.hasUpdated) this.suggestions.use(runtime, suggestions);
    if (runtime.session === this.session) return;
    this.session = runtime.session;
    this.opened = undefined;
  }

  override disconnectedCallback() {
    this.opened = undefined;
    super.disconnectedCallback();
  }

  private readonly close = () => {
    this.opened = undefined;
    this.requestUpdate();
  };

  protected override render() {
    const matches = readValue(this.suggestions.value).value ?? [];
    return html`
      ${matches.map((suggestion) =>
        nowInCatalog({
          title: `${counted(suggestion.spools.length, "custom spool is", "custom spools are")} now in the catalog`,
          detail: `${codesText(suggestion.spools)}, ${colorText(suggestion)}`,
          onReview: () => {
            this.opened = suggestion;
            this.requestUpdate();
          },
          scope: SCOPE,
        }),
      )}
      ${
        this.opened
          ? linkDialog({
              suggestion: this.opened,
              onLinked: this.close,
              onClose: this.close,
              scope: SCOPE,
            })
          : nothing
      }`;
  }
}

customElements.define("filament-suggested-links", SuggestedLinks);

export const suggestedLinks = () =>
  html`<filament-suggested-links class="filament-my-spools-suggestions"></filament-suggested-links>`;
