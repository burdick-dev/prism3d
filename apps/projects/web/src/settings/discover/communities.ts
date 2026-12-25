import { html, nothing } from "lit";
import { banner, button, cardHelp, field, scopeBadge } from "../ui";
import type { Community, DiscoverSettings } from "./api";
import type { DiscoverEditor } from "./editor";

export class Communities {
  private name = "";
  private host = "";
  private problem: { code: string; message: string } | undefined;

  constructor(
    private readonly editor: DiscoverEditor,
    private readonly update: () => void,
  ) {}

  reset() {
    this.name = "";
    this.host = "";
    this.problem = undefined;
  }

  render(settings: DiscoverSettings, stale: boolean) {
    const personal = settings.communities.filter(({ custom }) => custom);
    const builtIn = settings.communities.filter(({ custom }) => !custom);
    const disabled = stale || this.editor.busy;
    return html`<section class="settings-page-card projects-settings-community" aria-label="Discover communities"
      id="discover-communities" tabindex="-1">
      <header class="projects-settings-community-header">
        <div class="settings-page-heading-row">
          <h3 class="projects-settings-card-title">Discover communities</h3>${scopeBadge("Your profile")}
        </div>
        <p class="projects-settings-community-detail">Add a public model site to your Discover filters. Your choices don’t change anyone else’s.</p>
        ${cardHelp("discover-communities")}
      </header>
      ${
        builtIn.length
          ? html`<div class="projects-settings-built-in"><strong>Built-in communities</strong>
        <p class="projects-settings-note">${builtIn.map(({ name }) => name).join(" · ")}</p></div>`
          : nothing
      }
      ${
        personal.length
          ? html`<ul class="projects-settings-communities">
        ${personal.map(
          ({ name, domain }) => html`<li class="projects-settings-community-row">
          <div><strong>${name}</strong><p class="projects-settings-note">${domain} · Only you</p></div>
          ${button("Remove", () => void this.editor.save({ action: "remove_community", domain }), {
            variant: "secondary",
            label: `Remove ${name}`,
            disabled,
          })}
        </li>`,
        )}
      </ul>`
          : nothing
      }
      ${this.form(settings.communities, disabled)}
    </section>`;
  }

  private form(communities: Community[], disabled: boolean) {
    const { name, host, problem } = this;
    const submit = (event: Event) => {
      event.preventDefault();
      if (!disabled) void this.submit(communities);
    };
    return html`<form class="projects-settings-form" @submit=${submit}>
      <h4 class="projects-settings-card-title">Add a community</h4>
      <div class="projects-settings-community-fields">
        ${field(
          "Name",
          name,
          (value) => {
            this.name = value;
            this.update();
          },
          { required: true, disabled },
        )}
        ${field(
          "Domain",
          host,
          (value) => {
            this.host = value;
            this.problem = undefined;
            this.update();
          },
          { placeholder: "models.example", required: true, disabled, invalid: Boolean(problem) },
        )}
      </div>
      <p class="projects-settings-note">This filters search results. It does not connect to the site or sign you in.</p>
      ${problem ? banner(problem.code, problem.message) : nothing}
      <div class="projects-settings-actions">
        ${button("Add community", undefined, { type: "submit", disabled: disabled || !name.trim() || !host.trim() })}
      </div>
    </form>`;
  }

  private async submit(communities: Community[]) {
    const domain = this.host.trim().toLowerCase();
    const name = this.name.trim();
    this.problem = domainProblem(domain, communities);
    this.update();
    if (!this.problem && name && (await this.editor.save({ action: "add_community", community: { name, domain } }))) {
      this.reset();
      this.update();
    }
  }
}

// A community is a hostname, not a provider URL. The server checks whether it can be saved.
const hostName = /^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*[a-z0-9]$/;

function domainProblem(domain: string, communities: Community[]) {
  if (!hostName.test(domain)) {
    return {
      code: "invalid_domain",
      message: "Enter a public domain such as models.example, without a path or https://.",
    };
  }
  if (communities.some((community) => community.domain === domain)) {
    return { code: "duplicate_domain", message: "That domain is already a Discover community." };
  }
  return undefined;
}
