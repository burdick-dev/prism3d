import type {
  BrowserRuntime,
  DataOwner,
  Mutation,
  RequestContext,
  Resource,
  ResourceKey,
} from "@prism3d/shared/runtime";
import { RuntimeError } from "@prism3d/shared/runtime";

export const hostOwner: DataOwner = { id: "host" };
export const printerRecord = (id?: string) => ["printer", id ?? "new"];

/** Local printer endpoints already send an expired browser session back to sign-in. */
export function signInAgain(runtime: BrowserRuntime, document: Document) {
  if (runtime.apiBase("printers") !== "/api/printers/") return;
  const location = document.defaultView?.location;
  if (location) location.assign(`/login?next=${encodeURIComponent(location.pathname)}`);
}

export function post(context: RequestContext, path: string, draft: object, privateRequest = false) {
  return context.request(path, {
    method: "POST",
    headers: { Accept: "application/json", "Content-Type": "application/json" },
    body: JSON.stringify(draft),
    ...(privateRequest && { redirect: "error" }),
  });
}

export function record(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === "object" ? { ...value } : {};
}

export async function responseBody(response: Response) {
  const data: unknown = await response.json().catch(() => null);
  return record(data);
}

let probeId = 0;

/** Status-only POSTs are cancellable reads. Keep their payload and reply out of the query cache. */
export async function probe<T>(
  runtime: BrowserRuntime,
  owner: DataOwner,
  signal: AbortSignal,
  read: (context: RequestContext) => Promise<T>,
): Promise<T> {
  const session = runtime.session;
  let run: typeof read | undefined = read;
  let cleanup: (() => void) | undefined;
  return new Promise<T>((resolve, reject) => {
    const resource: Resource<null> = {
      owner: { id: owner.id },
      key: ["editor-probe", ++probeId],
      staleTime: Infinity,
      async read(context) {
        const request = run;
        run = undefined;
        if (!request || context.session !== session || signal.aborted) throw new RuntimeError("session-changed");
        const result = await request(context);
        context.signal.throwIfAborted();
        signal.throwIfAborted();
        resolve(result);
        return null;
      },
    };
    const abort = () => reject(new RuntimeError("session-changed"));
    const watch = runtime.watch(resource, (value) => {
      if (runtime.session !== session) abort();
      else if (value.status === "failed") reject(value.error);
      else if (value.status === "signed-out" || value.status === "not-installed")
        reject(new RuntimeError(value.status));
    });
    const cancel = () => {
      watch.unsubscribe();
      abort();
    };
    cleanup = () => {
      run = undefined;
      watch.unsubscribe();
      signal.removeEventListener("abort", cancel);
    };
    signal.addEventListener("abort", cancel, { once: true });
    if (signal.aborted) cancel();
  }).finally(() => cleanup?.());
}

/** Secret drafts and consent proofs are transient, not mutation-cache variables. */
export function write<Outcome>(
  runtime: BrowserRuntime,
  owner: DataOwner,
  key: ResourceKey,
  signal: AbortSignal,
  send: (context: RequestContext) => Promise<Outcome>,
  effects?: Mutation<void, Outcome>["effects"],
) {
  let run: typeof send | undefined = send;
  const clear = () => {
    run = undefined;
  };
  signal.addEventListener("abort", clear, { once: true });
  return runtime
    .mutate(
      {
        owner,
        record: () => key,
        async write(_, context) {
          const request = run;
          clear();
          signal.throwIfAborted();
          if (!request) throw new Error("The editor write has already been sent");
          return request(context);
        },
        ...(effects && { effects }),
      },
      undefined,
    )
    .finally(() => {
      signal.removeEventListener("abort", clear);
      clear();
    });
}
