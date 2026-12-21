import { Activity, createContext, type ReactNode, useContext, useEffect, useState } from "react";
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
  const { pathname, search, hash } = window.location;
  return loginPath(pathname + search + hash);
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

async function readAccess(signal: AbortSignal, requireProfile: boolean) {
  const response = await fetch("/api/session/permissions", {
    credentials: "same-origin",
    cache: "no-store",
    signal,
  });
  const data = response.ok ? await response.json() : null;
  if (response.status === 401 || (requireProfile && data?.role === "guest")) return null;
  if (!valid(data)) throw new Error("Unknown workshop access");
  return data;
}

/** A new identity needs a new page, not the old profile's query caches or open editors. */
export function WorkshopAccess({
  children,
  requireProfile = false,
}: {
  children: ReactNode;
  requireProfile?: boolean;
}) {
  const [access, setAccess] = useState<Access | null>(null);
  const [retry, setRetry] = useState<(() => void) | null>(null);
  useEffect(() => {
    let active: AbortController | undefined;
    let identity: string | undefined;
    function apply(data: Access | null) {
      setRetry(null);
      if (!data) {
        setAccess(null);
        window.location.assign(signInHere());
        return;
      }
      const next = JSON.stringify(data);
      if (identity !== undefined && identity !== next) {
        setAccess(null);
        window.location.reload();
        return;
      }
      identity = next;
      setAccess(data);
    }
    async function refresh() {
      active?.abort();
      const request = new AbortController();
      active = request;
      try {
        const data = await readAccess(request.signal, requireProfile);
        if (!request.signal.aborted) apply(data);
      } catch {
        if (!request.signal.aborted) setRetry(() => refresh);
      }
    }
    void refresh();
    const timer = window.setInterval(refresh, 30_000);
    window.addEventListener("focus", refresh);
    window.addEventListener("pageshow", refresh);
    return () => {
      active?.abort();
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
      window.removeEventListener("pageshow", refresh);
    };
  }, [requireProfile]);
  if (!access && !retry) return <main role="status">Checking workshop access…</main>;
  return (
    <>
      {retry && (
        <main role="alert">
          Could not verify workshop access.{" "}
          <button type="button" onClick={retry}>
            Retry
          </button>
        </main>
      )}
      {access && (
        <Activity mode={retry ? "hidden" : "visible"}>
          <AccessContext value={access}>{children}</AccessContext>
        </Activity>
      )}
    </>
  );
}
