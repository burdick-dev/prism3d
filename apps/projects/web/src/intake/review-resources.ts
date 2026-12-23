import { type BrowserRuntime, type Resource, ResourceController } from "@prism3d/shared/runtime";
import type { ReactiveControllerHost } from "lit";
import { html, nothing } from "lit";
import { filesResource } from "../project-files/file-api";
import { newId } from "../screen/id";
import { destinationsResource, projectResource, type StorageLocation } from "../screen/library";
import { projectsOwner } from "../screen/owner";
import type { BoundProject } from "./review-plan";
import { alert, button, intakeClass, readFeedback, select } from "./ui";

function reviewResource(id: string, review: string): Resource<BoundProject> {
  return {
    owner: projectsOwner,
    key: ["intake-review", id, review],
    staleTime: Infinity,
    async read(context) {
      const [project, history] = await Promise.all([
        projectResource(id).read(context),
        filesResource(id).read(context),
      ]);
      if (project.id !== id || !project.can_move || history.generation === undefined) {
        throw new Error("This project is no longer available for import.");
      }
      return {
        project,
        history,
        binding: { project_id: id, location_revision: project.location_revision, generation: history.generation },
      };
    },
  };
}

export class ProjectReview {
  private readonly resource: ResourceController<BoundProject>;
  private runtime: BrowserRuntime | undefined;
  private id: string | undefined;

  constructor(host: ReactiveControllerHost) {
    this.resource = new ResourceController(host);
  }

  use(runtime: BrowserRuntime | undefined, id?: string) {
    if (this.runtime === runtime && this.id === id) return;
    this.runtime = runtime;
    this.id = id;
    this.refresh();
  }

  refresh = () => {
    const { runtime, id } = this;
    this.resource.use(runtime, id ? reviewResource(id, newId()) : undefined);
  };

  get current() {
    const value = this.resource.value;
    return value?.status === "ready" ? value.data : undefined;
  }

  feedback(loading: string, failed: string) {
    return this.id ? readFeedback(this.resource.value, loading, failed, this.refresh) : nothing;
  }
}

export class LocationChoice {
  private readonly locations: ResourceController<StorageLocation[]>;
  private runtime: BrowserRuntime | undefined;
  /** `undefined` suggests a default once; an empty string waits for consent. */
  private id: string | undefined;
  private refreshKey: string | undefined;

  constructor(private readonly host: ReactiveControllerHost) {
    this.locations = new ResourceController(host);
  }

  use(runtime?: BrowserRuntime) {
    if (this.runtime === runtime) return;
    this.runtime = runtime;
    this.bind();
  }

  reset() {
    this.id = undefined;
    this.refreshKey = undefined;
  }

  refresh = () => {
    this.id = "";
    this.refreshKey = newId();
    this.bind();
  };

  get selection() {
    return this.id;
  }

  restore(selection?: string) {
    this.id = selection;
  }

  private bind() {
    const runtime = this.runtime;
    if (!runtime) {
      this.locations.use(undefined, undefined);
      return;
    }
    const resource = destinationsResource();
    const definition = this.refreshKey ? { ...resource, key: [...resource.key, this.refreshKey] } : resource;
    this.locations.use(runtime, definition);
  }

  private choose = (id: string) => {
    this.id = id;
    this.host.requestUpdate();
  };

  private get choices() {
    const read = this.locations.value;
    if (read?.status === "ready") {
      if (this.id === undefined) this.id = read.data.find((location) => location.is_default)?.id ?? "";
      return read.data;
    }
    return [];
  }

  get destination() {
    return this.choices.find(({ id, available }) => available && this.id === id);
  }

  render(disabled = false, pinned?: string) {
    if (pinned) return html`<p>Save to <strong>${pinned}</strong></p>`;
    const read = this.locations.value;
    if (read?.status !== "ready")
      return readFeedback(read, "Loading storage locations…", "Could not load storage locations.", this.refresh);
    const locations = this.choices;
    const first = locations[0];
    return html`<div class=${intakeClass("destination")}>
      ${locations.length === 1 && first ? this.single(first, disabled) : this.multiple(locations, disabled)}
      ${this.availability(locations)}
    </div>`;
  }

  private single(location: StorageLocation, disabled: boolean) {
    if (location.available && location.id !== this.id) {
      return html`Save to ${button(`Use ${location.name}`, () => this.choose(location.id), { disabled })}`;
    }
    return html`Save to <strong>${location.name}${location.available ? "" : " · Unavailable"}</strong>`;
  }

  private multiple(locations: StorageLocation[], disabled: boolean) {
    if (!locations.length) return nothing;
    const options = locations.map(({ id, name, available, is_default }) => ({
      id,
      label: `${name}${is_default ? " · Default" : ""}${available ? "" : " · Unavailable"}`,
      disabled: !available,
    }));
    return select(
      "Save to",
      this.id ?? "",
      this.choose,
      [{ id: "", label: "Choose a location", disabled: true }, ...options],
      disabled,
    );
  }

  private availability(locations: StorageLocation[]) {
    if (locations.some(({ available }) => available)) return nothing;
    return html`${
      locations.length
        ? alert("none_available", "No available storage locations.")
        : alert("no_location", "Add a location in Settings → Library, then try again.")
    }
      ${button("Try again", this.refresh, { secondary: true })}`;
  }
}
