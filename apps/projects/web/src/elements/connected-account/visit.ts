import type { Session } from "@prism3d/shared/runtime";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { projectsOwner } from "../../settings/owner";

export function eligibleIdentity(settings: SectionContext | undefined) {
  if (!settings || settings.standaloneFilament || !settings.installed.some(({ id }) => id === projectsOwner.id)) {
    return undefined;
  }
  return profileIdentity(settings.session);
}

export function profileIdentity(session: Session | null | undefined) {
  if (!session || session.access.role === "guest") return undefined;
  const { epoch, access } = session;
  return JSON.stringify([epoch, access.profile, access.role, access.version]);
}

export function signInLocation(address: string) {
  const current = new URL(address);
  for (const key of ["community", "prusa", "prusa_id"]) current.searchParams.delete(key);
  const next = current.pathname === "/settings" ? `/settings${current.search}${current.hash}` : "/settings";
  return `/login?next=${encodeURIComponent(next)}`;
}
