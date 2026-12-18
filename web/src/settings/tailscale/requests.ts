import { loginPath } from "../../sign-in/flow";
import { unchanged, unconfirmed } from "../address-list/requests";
import { announce, type Connection, path, unread } from "./connection";

/** What the Tailscale section shows, and how a request changes it. */
export type Screen = {
  show: (connection: Connection | null) => void;
  /** This filament service has no Tailscale settings, so the section is left out (ADR 0011). */
  hide: () => void;
  setError: (error: string | null) => void;
  setNotice: (notice: string | null) => void;
};

const signIn = () => window.location.assign(loginPath("/settings"));

/** Reads the saved token's state, which reads the tailnet again when the last read is stale. */
export async function load(screen: Screen): Promise<void> {
  const response = await fetch(path, { credentials: "same-origin" }).catch(() => null);
  if (response?.status === 401) return signIn();
  if (response?.status === 404) return screen.hide();
  const body = response?.ok ? ((await response.json().catch(() => null)) as { connection?: Connection } | null) : null;
  if (!body || body.connection === undefined) return screen.setError(unread);
  screen.show(body.connection);
  screen.setError(null);
  announce();
}

/**
 * Saves a token once Tailscale accepts it. Answers null once saved, or why it was not for the form
 * to show. A lost answer reloads, which shows whether it was saved.
 */
export async function save(secret: string, clientId: string, screen: Screen): Promise<string | null> {
  const response = await fetch(path, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ secret, client_id: clientId || null }),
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
  const body = (await response.json().catch(() => null)) as { connection?: Connection; error?: string } | null;
  if (response.status === 422) return body?.error ?? unchanged;
  if (!response.ok || !body?.connection) return unchanged;
  screen.show(body.connection);
  announce();
  return null;
}

/** Forgets the token and the devices. The allowlist's entries stay, as ordinary ones. */
export async function forget(screen: Screen): Promise<void> {
  const status = await fetch(path, { method: "DELETE", credentials: "same-origin" }).then(
    (response) => response.status,
    () => null,
  );
  if (status === 401) return signIn();
  if (status === 204) {
    screen.show(null);
    announce();
    return;
  }
  screen.setNotice(status === null ? unconfirmed : unchanged);
  if (status === null) await load(screen);
}
