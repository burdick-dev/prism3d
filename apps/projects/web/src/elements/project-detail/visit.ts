import { type BrowserRuntime, type Resource, ResourceController } from "@prism3d/shared/runtime";
import type { LitElement } from "lit";
import { filesResource, type ProjectHistory, refreshFilesKeys } from "../../project-files/file-api";
import { type Project, projectResource } from "../../screen/library";
import { projectsOwner } from "../../screen/owner";
import { detailId, readData } from "./ui";

const detailReadLimit = 23;

export class DetailVisit {
  readonly project: ResourceController<Project>;
  readonly files: ResourceController<ProjectHistory>;
  runtime: BrowserRuntime | undefined;
  session: BrowserRuntime["session"] | undefined;
  resource: Resource<Project> | undefined;
  generation = 0;
  private readonly key = detailId("visit");
  private id = "";
  private filesFor = "";
  private polling: ReturnType<typeof setTimeout> | undefined;
  private detailReads = 0;

  constructor(host: LitElement) {
    this.project = new ResourceController(host);
    this.files = new ResourceController(host);
  }

  use(id: string, runtime: BrowserRuntime) {
    const session = runtime.session;
    const changed = id !== this.id || runtime !== this.runtime || session !== this.session;
    if (changed) {
      this.reset();
      this.id = id;
      this.runtime = runtime;
      this.session = session;
      this.resource = id ? this.detailResource(id) : undefined;
      this.project.use(runtime, this.resource);
    }
    const project = this.record;
    const files = project?.file_count === undefined ? "" : project.id;
    if (files !== this.filesFor) {
      this.filesFor = files;
      this.files.use(runtime, files ? filesResource(files) : undefined);
    }
    return changed;
  }

  private detailResource(id: string): Resource<Project> {
    const source = projectResource(id);
    // Returning from Workspace must verify current membership before drawing cached data.
    return { ...source, key: [...source.key, this.key, this.generation] };
  }

  reset() {
    ++this.generation;
    this.runtime = undefined;
    this.session = undefined;
    this.resource = undefined;
    this.id = "";
    this.filesFor = "";
    this.project.use(undefined, undefined);
    this.files.use(undefined, undefined);
    this.detailReads = 0;
    this.stopDetailUpdates();
  }

  get record() {
    return readData(this.project.value);
  }
  get history() {
    return readData(this.files.value);
  }

  poll() {
    if (!this.record?.details_pending || this.detailReads >= detailReadLimit - 1) {
      this.stopDetailUpdates();
    } else if (this.polling === undefined) {
      this.polling = setTimeout(() => {
        this.polling = undefined;
        ++this.detailReads;
        this.project.retry();
        // Equal cached answers are not emitted by the resource observer.
        this.poll();
      }, 1500);
    }
  }

  private stopDetailUpdates() {
    clearTimeout(this.polling);
    this.polling = undefined;
  }

  recheckFiles() {
    const { id, runtime } = this;
    if (!id || !runtime) return;
    void runtime
      .mutate(
        {
          owner: projectsOwner,
          record: () => projectResource(id).key,
          write: async () => undefined,
          effects: (_, __, cache) => cache.invalidate(...refreshFilesKeys(id)),
        },
        undefined,
      )
      .catch(() => undefined);
  }

  reloadProject() {
    return this.resource ? this.reload(this.resource, () => this.project.retry()) : Promise.resolve(false);
  }

  reloadFiles() {
    return this.id ? this.reload(filesResource(this.id), () => this.files.retry()) : Promise.resolve(false);
  }

  private async reload<T>(resource: Resource<T>, retry: () => void) {
    const { id, runtime, generation } = this;
    if (!id || !runtime) return false;
    try {
      await runtime.mutate<void, T>(
        {
          owner: projectsOwner,
          record: () => projectResource(id).key,
          write: (_, context) => resource.read(context),
          effects: (data, _, cache) => cache.replace(resource, data),
        },
        undefined,
      );
      return this.generation === generation;
    } catch {
      if (this.generation === generation) retry();
      return false;
    }
  }
}
