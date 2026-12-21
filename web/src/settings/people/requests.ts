import { signInToSettings as signIn } from "../paths";
import {
  badLabel,
  lastProfile,
  type NewInvite,
  type Outcome,
  outcome,
  type People,
  type ShownCode,
  unchanged,
  unconfirmed,
  unread,
  unreadCode,
  unreadDeviceCode,
} from "./people";

/** What the people section shows, and how a request changes it. */
export type Screen = {
  show: (list: People) => void;
  setError: (error: string | null) => void;
  setNotice: (notice: string) => void;
  setCreated: (created: NewInvite) => void;
  /** Shows a device or recovery code once. */
  setCode: (code: ShownCode | null) => void;
  /** Takes away a row the server confirmed is gone, before the list is read again. */
  forget: (id: string) => void;
};

/** Reads the list into the screen, or says it could not be read. */
export async function load(screen: Screen): Promise<void> {
  const response = await fetch("/api/people", { credentials: "same-origin" }).catch(() => null);
  if (response?.status === 401) return signIn();
  const body = response?.ok ? ((await response.json().catch(() => null)) as People | null) : null;
  if (!body) return screen.setError(unread);
  screen.show(body);
  screen.setError(null);
}

/** Makes an invite and shows its code once. */
export async function invite(screen: Screen): Promise<void> {
  const response = await fetch("/api/people/invites", { method: "POST", credentials: "same-origin" }).catch(() => null);
  if (!response) {
    screen.setNotice(unconfirmed);
    return load(screen);
  }
  if (response.status === 401) return signIn();
  if (response.status !== 201) return screen.setNotice(unchanged);
  const made = (await response.json().catch(() => null)) as NewInvite | null;
  if (made) screen.setCreated(made);
  else screen.setNotice(unreadCode);
  await load(screen);
}

/**
 * Issues a device or recovery code for the current profile only.
 * Nothing is listed for either: the list is read again only when the answer did not arrive.
 */
export async function makeCode(forWhom: ShownCode["for"], screen: Screen): Promise<void> {
  screen.setCode(null);
  const path = forWhom === "you" ? "/api/people/device-code" : `/api/people/${forWhom}/recovery-code`;
  const response = await fetch(path, { method: "POST", credentials: "same-origin" }).catch(() => null);
  if (!response) {
    screen.setNotice(unconfirmed);
    return load(screen);
  }
  if (response.status === 401) return signIn();
  if (response.status === 404) return load(screen);
  if (response.status === 403) return screen.setNotice("Sign out and sign in again before making a code.");
  if (response.status !== 201) return screen.setNotice(unchanged);
  const made = (await response.json().catch(() => null)) as ShownCode["made"] | null;
  if (made) screen.setCode({ for: forWhom, made });
  else screen.setNotice(unreadDeviceCode);
}

/** Renames one of your own passkeys. True once the new name is saved. */
export async function rename(id: string, label: string, screen: Screen): Promise<boolean> {
  const response = await fetch(`/api/people/passkeys/${id}`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ label }),
    credentials: "same-origin",
  }).catch(() => null);
  if (response?.status === 401) {
    signIn();
    return false;
  }
  if (response?.status === 400) {
    screen.setNotice(badLabel);
    return false;
  }
  if (!response) screen.setNotice(unconfirmed);
  else if (response.status !== 204 && response.status !== 404) screen.setNotice(unchanged);
  await load(screen);
  return response?.status === 204;
}

/**
 * Removes a profile or a passkey, or withdraws an invite, by its id at `path`. True once it is
 * gone. `last` says why the server kept the last way in.
 */
export async function remove(path: string, screen: Screen, last = lastProfile): Promise<boolean> {
  const notices: Partial<Record<Outcome, string>> = { last, failed: unchanged, unconfirmed };
  const status = await fetch(path, { method: "DELETE", credentials: "same-origin" }).then(
    (response) => response.status,
    () => null,
  );
  const result = outcome(status);
  if (result === "unauthorized") signIn();
  const notice = notices[result];
  if (notice) screen.setNotice(notice);
  if (result === "done") screen.forget(path.slice(path.lastIndexOf("/") + 1));
  if (result === "done" || result === "unconfirmed") await load(screen);
  return result === "done";
}
