import type { BrowserRuntime } from "@prism3d/shared/runtime";
import type { ReactiveControllerHost } from "lit";
import {
  type DiscoverMatches,
  isEngineIssue,
  mergePage,
  type SearchIssue,
  type SearchReply,
  type SearchScope,
  searchDiscover,
} from "./data";

interface SearchRequest {
  readonly scope: SearchScope;
  readonly previous?: DiscoverMatches;
}

type ActiveSearch = { readonly request: SearchRequest } & (
  | { readonly status: "ready"; readonly matches: DiscoverMatches }
  | { readonly status: "pending" | SearchIssue; readonly matches: DiscoverMatches | undefined }
);

let nextRequest = 0;

/** Submitted scope is independent of the live form and belongs only to this visit. */
export class SubmittedSearch {
  state: ActiveSearch | undefined;
  readonly blocked = new Set<string>();
  private runtime: BrowserRuntime | undefined;
  private session: BrowserRuntime["session"] | undefined;

  constructor(
    private readonly host: ReactiveControllerHost,
    private readonly refreshEngines: () => void,
  ) {}

  use(runtime: BrowserRuntime) {
    this.runtime = runtime;
    this.session = runtime.session;
  }

  reset() {
    this.state = undefined;
    this.blocked.clear();
    this.runtime = undefined;
  }

  submit(scope: SearchScope) {
    // An explicit new search may supersede a continuation, not an
    // outstanding first page that would spend a second credit.
    if (this.state?.status === "pending" && !this.state.matches) return;
    void this.send({ scope });
  }

  more() {
    const { state } = this;
    const page = state?.matches?.next_page;
    if (state?.status !== "ready" || !page) return;
    void this.send({
      scope: { ...state.request.scope, page },
      previous: state.matches,
    });
  }

  retry() {
    const request = this.state?.request;
    if (!request || this.state?.status === "pending") return;
    void this.send(request);
  }

  restart() {
    const scope = this.state?.request.scope;
    if (!scope) return;
    const { provider, query, domains } = scope;
    this.submit({ provider, query, domains });
  }

  private async send(request: SearchRequest) {
    const { runtime, session } = this;
    if (!runtime || !session || runtime.session !== session) return;
    const pending: ActiveSearch = { request, status: "pending", matches: request.previous };
    this.state = pending;
    this.host.requestUpdate();
    const { scope, previous } = request;
    const reply = await runtime
      .mutate(searchDiscover, { id: ++nextRequest, scope, revision: previous?.searxng_revision })
      .catch(() => ({ kind: "search_unavailable" as const }));
    if (this.state !== pending || runtime.session !== session) return;
    this.state = this.settled(pending, reply);
    this.host.requestUpdate();
  }

  private settled(pending: ActiveSearch, reply: SearchReply): ActiveSearch {
    if (reply.kind !== "results") return this.refused(pending, reply.kind);
    const { request } = pending;
    const { scope, previous } = request;
    if (previous && previous.searxng_revision !== reply.page.searxng_revision) {
      return this.refused(pending, "searxng_engines_changed");
    }
    return { request, status: "ready", matches: mergePage(reply.page, scope.page ?? 1, previous) };
  }

  private refused(pending: ActiveSearch, status: SearchIssue): ActiveSearch {
    if (status === "search_provider_setup_required") this.blocked.add(pending.request.scope.provider);
    if (isEngineIssue(status)) this.refreshEngines();
    return { ...pending, status };
  }
}
