import { type BrowserRuntime, type Resource, ResourceController } from "@prism3d/shared/runtime";
import type { ReactiveControllerHost } from "lit";
import { libraryResource } from "../screen/library";
import { designsResource } from "./api";
import type { DesignQueue, LibraryTarget } from "./model";
import {
  choicesResource,
  type ReferenceChoice,
  type ReferenceKind,
  type ResolvedReference,
  referenceResource,
} from "./references";

// A cached ready ReadValue says nothing about an in-flight access check.
// Isolate these checks by visit/generation instead of treating cached readiness as authority.
class FreshCheck<T> extends ResourceController<T> {
  private runtime: BrowserRuntime | undefined;
  private key: string | undefined;
  private binding = 0;

  bind(runtime: BrowserRuntime | undefined, key: string | undefined, resource: Resource<T> | undefined) {
    if (runtime === this.runtime && key === this.key) return;
    this.runtime = runtime;
    this.key = key;
    this.binding += 1;
    this.use(runtime, key === undefined || !resource ? undefined : fresh(resource, `${key}:${this.binding}`));
  }
}

function fresh<T>(resource: Resource<T>, verification: string): Resource<T> {
  return { ...resource, staleTime: 0, key: [...resource.key, "design-check", verification] };
}

type Library = Awaited<ReturnType<ReturnType<typeof libraryResource>["read"]>>;

export class DesignReads {
  readonly queue: FreshCheck<DesignQueue>;
  readonly library: FreshCheck<Library>;
  readonly reference: FreshCheck<ResolvedReference>;
  readonly choices: FreshCheck<readonly ReferenceChoice[]>;

  constructor(host: ReactiveControllerHost) {
    this.queue = new FreshCheck(host);
    this.library = new FreshCheck(host);
    this.reference = new FreshCheck(host);
    this.choices = new FreshCheck(host);
  }

  bindQueue(runtime: BrowserRuntime | undefined, visit: string, check: number) {
    this.queue.bind(runtime, runtime ? `${visit}:${check}` : undefined, designsResource(visit, check));
  }

  bindDetails(runtime: BrowserRuntime | undefined, check: string, needs: ReadNeeds) {
    const { library, target, choices } = needs;
    this.library.bind(runtime, library ? check : undefined, library ? libraryResource() : undefined);
    this.reference.bind(runtime, target && `${check}:${JSON.stringify(target)}`, target && referenceResource(target));
    this.choices.bind(runtime, choices && `${check}:${JSON.stringify(choices)}`, choices && choicesResource(choices));
  }
}

export interface ReadNeeds {
  readonly library?: boolean;
  readonly target?: LibraryTarget | undefined;
  readonly choices?: { projectId: string; kind: ReferenceKind } | undefined;
}
