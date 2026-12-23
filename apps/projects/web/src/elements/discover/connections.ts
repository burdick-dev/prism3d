import { type BrowserRuntime, type ReadValue, ResourceController } from "@prism3d/shared/runtime";
import type { LitElement } from "lit";
import { hasBuiltIn } from "../../discover/providers";
import { type Library, libraryResource } from "../../screen/library";
import {
  DiscoverError,
  type DiscoverSettings,
  discoverSettings,
  type Engines,
  engineCatalog,
} from "../../settings/discover/api";

// Share both Settings cache keys. A fresh visit rechecks the saved preference
// and engine selection without holding the whole form for a hosted default.
const settingsForVisit = { ...discoverSettings, staleTime: 0 };
const enginesForVisit = { ...engineCatalog, staleTime: 0 };

export class DiscoverConnections {
  readonly settings: ResourceController<DiscoverSettings>;
  readonly engines: ResourceController<Engines | null>;
  readonly library: ResourceController<Library>;
  private runtime: BrowserRuntime | undefined;
  private searchRuntime: BrowserRuntime | undefined;
  private engineRuntime: BrowserRuntime | undefined;

  constructor(host: LitElement) {
    this.settings = new ResourceController(host);
    this.engines = new ResourceController(host);
    this.library = new ResourceController(host);
  }

  use(runtime: BrowserRuntime) {
    if (runtime !== this.runtime) {
      this.runtime = runtime;
      this.settings.use(runtime, settingsForVisit);
    }
    const signedIn = this.signedOut ? undefined : runtime;
    if (signedIn !== this.searchRuntime) {
      this.searchRuntime = signedIn;
      this.library.use(signedIn, signedIn ? libraryResource() : undefined);
    }
    const engineRuntime = hasBuiltIn(this.configuration) ? signedIn : undefined;
    if (engineRuntime !== this.engineRuntime) {
      this.engineRuntime = engineRuntime;
      this.engines.use(engineRuntime, engineRuntime ? enginesForVisit : undefined);
    }
  }

  get configuration() {
    return data(this.settings.value);
  }

  get catalog() {
    return data(this.engines.value);
  }

  get checkingEngines() {
    const status = this.engines.value?.status;
    return hasBuiltIn(this.configuration) && (status === undefined || status === "loading");
  }

  catalogUnavailable(provider: string) {
    return this.engines.value?.status === "failed" || (provider === "searxng" && this.catalog === null);
  }

  get signedOut() {
    const session = this.runtime?.session;
    const settings = this.settings.value;
    return (
      !session ||
      session.access.role === "guest" ||
      settings?.status === "signed-out" ||
      (settings?.status === "failed" && settings.error instanceof DiscoverError && settings.error.status === 401)
    );
  }

  get canImport() {
    return this.intakeLibrary?.storage_configured === true;
  }

  get intakeLibrary() {
    return this.library.value?.status === "ready" ? this.library.value.data : undefined;
  }
}

function data<T>(value: ReadValue<T> | undefined) {
  return value && "data" in value ? value.data : undefined;
}
