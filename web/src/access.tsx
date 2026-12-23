import { Activity, type ComponentType, createContext, type ReactNode, useContext, useEffect, useState } from "react";
import { appHref, appPath, displayProfile } from "./app-path";
import { useHomeAssistantApp } from "./filament/host";
import { setLitSession } from "./lit-slice/document";
import { loginPath } from "./sign-in/flow";

type Profile = { profile: string; version: number };
export type Access =
  | { role: "guest" }
  | (Profile & { role: "member"; printer_ids: string[] | null })
  | (Profile & { role: "admin" });

export const AccessContext = createContext<Access>({ role: "guest" });

export function useAccess() {
  return useContext(AccessContext);
}

export function signInHere() {
  const { search, hash } = window.location;
  return loginPath(appPath() + search + hash);
}

function validProfile({ profile, version }: Profile) {
  return typeof profile === "string" && profile.length > 0 && Number.isSafeInteger(version);
}

function valid(value: Access | null): value is Access {
  if (value?.role === "guest") return true;
  if (value?.role !== "member" && value?.role !== "admin") return false;
  if (!validProfile(value)) return false;
  return (
    value.role === "admin" ||
    value.printer_ids === null ||
    (Array.isArray(value.printer_ids) && value.printer_ids.every((id) => typeof id === "string"))
  );
}

export type AccessFailure = { status: 401 | 403 | 503; retry: () => void };

async function readAccess(signal: AbortSignal, requireProfile: boolean): Promise<Access | AccessFailure["status"]> {
  const response = await fetch(appHref("/api/session/permissions"), {
    credentials: "same-origin",
    cache: "no-store",
    signal,
  });
  if (response.status === 401 || response.status === 403) return response.status;
  const data = response.ok ? await response.json() : null;
  if (requireProfile && data?.role === "guest") return 401;
  return valid(data) ? data : 503;
}

function usePermissions(requireProfile: boolean) {
  const ingress = useHomeAssistantApp();
  const [access, setAccess] = useState<Access | null>(null);
  const [failure, setFailure] = useState<AccessFailure | null>(null);
  useEffect(() => {
    let active: AbortController | undefined;
    let identity: string | undefined;
    function fail(status: AccessFailure["status"]) {
      setLitSession(null);
      if (ingress || status === 401) setAccess(null);
      if (!ingress && status === 401) return window.location.assign(signInHere());
      setFailure({ status, retry: refresh });
    }
    function denied(event: Event) {
      active?.abort();
      const status = (event as CustomEvent<unknown>).detail;
      fail(status === 403 || status === 503 ? status : 401);
    }
    function apply(data: Access) {
      setFailure(null);
      // A new identity needs a new page, not the old profile's query caches or open editors.
      const next = JSON.stringify(data);
      if (identity !== undefined && identity !== next) {
        setLitSession(null);
        setAccess(null);
        window.location.reload();
        return;
      }
      identity = next;
      displayProfile(data.role === "guest" ? undefined : data.profile);
      setLitSession({ epoch: 0, access: data });
      setAccess(data);
    }
    async function refresh() {
      active?.abort();
      const request = new AbortController();
      active = request;
      const data = await readAccess(request.signal, requireProfile || ingress).catch(() => 503 as const);
      if (request.signal.aborted) return;
      if (typeof data === "number") fail(data);
      else apply(data);
    }
    void refresh();
    const timer = window.setInterval(refresh, 30_000);
    window.addEventListener("focus", refresh);
    window.addEventListener("pageshow", refresh);
    window.addEventListener("prism3d:refresh-access", refresh);
    if (ingress) window.addEventListener("prism3d:ingress-denied", denied);
    return () => {
      active?.abort();
      displayProfile(undefined);
      setLitSession(null);
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
      window.removeEventListener("pageshow", refresh);
      window.removeEventListener("prism3d:refresh-access", refresh);
      window.removeEventListener("prism3d:ingress-denied", denied);
    };
  }, [requireProfile, ingress]);
  return { access, failure, ingress };
}

export function WorkshopAccess({
  children,
  requireProfile = false,
  ingressFailure: IngressFailure,
}: {
  children: ReactNode;
  requireProfile?: boolean;
  ingressFailure?: ComponentType<AccessFailure>;
}) {
  const { access, failure, ingress } = usePermissions(requireProfile);
  if (!access && !failure)
    return (
      <main role="status" data-state="checking">
        Checking workshop access…
      </main>
    );
  if (failure && ingress && IngressFailure) return <IngressFailure {...failure} />;
  return (
    <AccessContent access={access} failure={failure}>
      {children}
    </AccessContent>
  );
}

// Local hosts keep editors mounted across transient failures. Ingress
// failures unmount this subtree and discard the previous account's drafts.
function AccessContent({
  access,
  failure,
  children,
}: {
  access: Access | null;
  failure: AccessFailure | null;
  children: ReactNode;
}) {
  return (
    <>
      {failure && (
        <main role="alert">
          Could not verify workshop access.{" "}
          <button type="button" onClick={failure.retry}>
            Retry
          </button>
        </main>
      )}
      {access && (
        <Activity mode={failure ? "hidden" : "visible"}>
          <AccessContext value={access}>{children}</AccessContext>
        </Activity>
      )}
    </>
  );
}
