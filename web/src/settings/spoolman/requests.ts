import { loginPath } from "../../sign-in/flow";
import { type Address, unchanged, unconfirmed, unread } from "./addresses";

const path = "/api/filament/spoolman/addresses";
const signIn = () => window.location.assign(loginPath("/settings"));

/** What the section shows, and how a request changes it. */
export type Screen = {
  show: (addresses: Address[]) => void;
  /** This filament service has no Spoolman-compatible API, so the section is left out (ADR 0011). */
  hide: () => void;
  setError: (error: string | null) => void;
  setNotice: (notice: string | null) => void;
};

/** Reads the addresses into the screen, or says why they could not be read. */
export async function load(screen: Screen): Promise<void> {
  const response = await fetch(path, { credentials: "same-origin" }).catch(() => null);
  if (response?.status === 401) return signIn();
  if (response?.status === 404) return screen.hide();
  const body = response?.ok ? ((await response.json().catch(() => null)) as { addresses: Address[] } | null) : null;
  if (!body) return screen.setError(unread);
  screen.show(body.addresses);
  screen.setError(null);
}

/** The server's words for a request it refused, such as an address another entry covers. */
async function refusal(response: Response): Promise<string> {
  const body = (await response.json().catch(() => null)) as { error?: string } | null;
  return body?.error ?? unchanged;
}

/**
 * Adds an entry. Answers null once it is added, or the server's refusal for the form to show. A
 * lost answer reloads the list, which shows whether it was added.
 */
export async function add(network: string, name: string, screen: Screen): Promise<string | null> {
  const response = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ network, name }),
    credentials: "same-origin",
  }).catch(() => null);
  if (!response) {
    screen.setNotice(unconfirmed);
    await load(screen);
    return null;
  }
  if (response.status === 401) {
    signIn();
    return unchanged;
  }
  if (response.status === 409 || response.status === 422) return refusal(response);
  if (response.status !== 201) return unchanged;
  await load(screen);
  return null;
}

/** Removes an entry. True once it is gone, including when someone else removed it first. */
export async function remove(id: string, screen: Screen): Promise<boolean> {
  const status = await fetch(`${path}/${id}`, { method: "DELETE", credentials: "same-origin" }).then(
    (response) => response.status,
    () => null,
  );
  if (status === 401) {
    signIn();
    return false;
  }
  return settled(status, screen);
}

/**
 * What a remove's answer means: true when the entry is gone. The list is read again unless the
 * server said nothing changed.
 */
async function settled(status: number | null, screen: Screen): Promise<boolean> {
  const gone = status === 204 || status === 404;
  if (!gone) screen.setNotice(status === null ? unconfirmed : unchanged);
  if (gone || status === null) await load(screen);
  return gone;
}
