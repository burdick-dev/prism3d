import { loginPath } from "../../sign-in/flow";
import { type Client, lostRegistration, type Registered, unchanged, unconfirmed, unread, unshown } from "./clients";

const path = "/api/filament/clients";
const signIn = () => window.location.assign(loginPath("/settings"));

/** What the section shows, and how a request changes it. */
export type Screen = {
  show: (clients: Client[]) => void;
  /** The workshop runs without sign-in, so there are no clients to list or register. */
  close: () => void;
  /** This filament service has no API clients, so the section is left out (ADR 0011). */
  hide: () => void;
  setError: (error: string | null) => void;
  setNotice: (notice: string) => void;
  /** Shows a new client's secret once. */
  setRegistered: (registered: Registered) => void;
};

/** Reads the clients into the screen, or says why there are none to show. */
export async function load(screen: Screen): Promise<void> {
  const response = await fetch(path, { credentials: "same-origin" }).catch(() => null);
  if (response?.status === 401) return signIn();
  if (response?.status === 403) return screen.close();
  if (response?.status === 404) return screen.hide();
  const body = response?.ok ? ((await response.json().catch(() => null)) as { clients: Client[] } | null) : null;
  if (!body) return screen.setError(unread);
  screen.show(body.clients);
  screen.setError(null);
}

/** The server's words for a request it refused, such as a name already in use. */
async function refusal(response: Response): Promise<string> {
  const body = (await response.json().catch(() => null)) as { error?: string } | null;
  return body?.error ?? unchanged;
}

/**
 * Registers a client and shows its secret once. True once the form is done with: the client is
 * registered, or the answer was lost and the client may be. Sending it again would only be refused
 * for its name, so a lost answer closes the form too.
 */
export async function register(name: string, scopes: string[], screen: Screen): Promise<boolean> {
  const response = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ name, scopes }),
    credentials: "same-origin",
  }).catch(() => null);
  if (!response) {
    screen.setNotice(lostRegistration);
    await load(screen);
    return true;
  }
  if (response.status === 401) {
    signIn();
    return false;
  }
  if (response.status === 403) {
    screen.close();
    return false;
  }
  if (response.status !== 201) {
    screen.setNotice(response.status === 409 || response.status === 422 ? await refusal(response) : unchanged);
    return false;
  }
  const made = (await response.json().catch(() => null)) as Registered | null;
  if (made) screen.setRegistered(made);
  else screen.setNotice(unshown);
  await load(screen);
  return true;
}

/**
 * Revokes a client. True once there is nothing left to confirm: the client is gone, including when
 * someone else revoked it first, or sign-in went off, so no client can be changed here.
 */
export async function revoke(id: string, screen: Screen): Promise<boolean> {
  const status = await fetch(`${path}/${id}`, { method: "DELETE", credentials: "same-origin" }).then(
    (response) => response.status,
    () => null,
  );
  if (status === 401) {
    signIn();
    return false;
  }
  if (status === 403) {
    screen.close();
    return true;
  }
  const gone = status === 204 || status === 404;
  if (status === null) screen.setNotice(unconfirmed);
  else if (!gone) screen.setNotice(unchanged);
  if (gone || status === null) await load(screen);
  return gone;
}
