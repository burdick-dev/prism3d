import { createContext, type ReactNode, useContext, useEffect, useState } from "react";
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

function valid(value: Access | null): value is Access {
  if (value?.role === "guest") return true;
  if (value?.role !== "member" && value?.role !== "admin") return false;
  if (!value.profile || typeof value.profile !== "string" || !Number.isSafeInteger(value.version)) return false;
  return (
    value.role === "admin" ||
    value.printer_ids === null ||
    (Array.isArray(value.printer_ids) && value.printer_ids.every((id) => typeof id === "string"))
  );
}

/** A new identity needs a new page, not the old profile's query caches or open editors. */
export function WorkshopAccess({
  children,
  requireProfile = false,
}: {
  children: ReactNode;
  requireProfile?: boolean;
}) {
  const [access, setAccess] = useState<Access | "failed" | null>(null);
  useEffect(() => {
    let active: AbortController | undefined;
    let identity: string | undefined;
    async function refresh() {
      active?.abort();
      const request = new AbortController();
      active = request;
      try {
        const response = await fetch("/api/session/permissions", {
          credentials: "same-origin",
          cache: "no-store",
          signal: request.signal,
        });
        const data = response.ok ? await response.json() : null;
        if (request.signal.aborted) return;
        if (response.status === 401 || (requireProfile && data?.role === "guest")) {
          setAccess(null);
          window.location.assign(signInHere());
          return;
        }
        if (!valid(data)) throw new Error("Unknown workshop access");
        const next = JSON.stringify(data);
        if (identity !== undefined && identity !== next) {
          setAccess(null);
          window.location.reload();
          return;
        }
        identity = next;
        setAccess(data);
      } catch {
        if (!request.signal.aborted) setAccess("failed");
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
  if (access === "failed")
    return (
      <main role="alert">
        Could not verify workshop access. <a href={window.location.href}>Retry</a>
      </main>
    );
  if (!access) return <main role="status">Checking workshop access…</main>;
  return <AccessContext value={access}>{children}</AccessContext>;
}
