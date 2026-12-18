import { loginPath } from "../../sign-in/flow";

/**
 * A settings list of addresses kept by the filament service, such as the Spoolman-compatible API's
 * allowlist and the trusted proxies (ADR 0014, ADR 0025): where it is, and what its answer holds.
 */
export type List<Read> = {
  path: string;
  /** What to say when the list can't be read. */
  unread: string;
  /** What the section shows from the list's answer, or null when the answer is not one. */
  read: (body: unknown) => Read | null;
};

/** What a section shows, and how a request changes it. */
export type Screen<Read> = {
  show: (read: Read) => void;
  /** This filament service has no such list, so the section is left out (ADR 0011). */
  hide: () => void;
  setError: (error: string | null) => void;
  setNotice: (notice: string | null) => void;
};

export const unchanged = "Nothing was changed. Try again.";
export const unconfirmed =
  "The connection dropped, so the change could not be confirmed. The list shows what was saved.";
export const noAddress = "Give the address.";
export const noName = "Say what is at this address.";

/** Sends someone whose session ended to sign in, and back to Settings. */
const signIn = () => window.location.assign(loginPath("/settings"));

/** Reads the list into the screen, or says why it could not be read. */
export async function load<Read>(list: List<Read>, screen: Screen<Read>): Promise<void> {
  const response = await fetch(list.path, { credentials: "same-origin" }).catch(() => null);
  if (response?.status === 401) return signIn();
  if (response?.status === 404) return screen.hide();
  const body = response?.ok ? await response.json().catch(() => null) : null;
  const read = body ? list.read(body) : null;
  if (!read) return screen.setError(list.unread);
  screen.show(read);
  screen.setError(null);
}

/** The server's words for a request it refused, such as an address another entry covers. */
async function refusal(response: Response): Promise<string> {
  const body = (await response.json().catch(() => null)) as { error?: string } | null;
  return body?.error ?? unchanged;
}

/**
 * How a change sent to a list ended: `done` once made and the list reread, `lost` when its answer
 * never came (the screen says so and the list is reread, which shows whether it was made), or why
 * it was not made.
 */
export type Sent = "done" | "lost" | string;

/** Sends a change that answers 201 once made, such as adding an entry, to `path` of `list`. */
export async function send<Read>(list: List<Read>, path: string, body: unknown, screen: Screen<Read>): Promise<Sent> {
  const response = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    credentials: "same-origin",
  }).catch(() => null);
  if (!response) {
    screen.setNotice(unconfirmed);
    await load(list, screen);
    return "lost";
  }
  if (response.status === 401) {
    signIn();
    return unchanged;
  }
  if ([404, 409, 422].includes(response.status)) return refusal(response);
  if (response.status !== 201) return unchanged;
  await load(list, screen);
  return "done";
}

/**
 * Adds an entry. Answers null once it is added, or the server's refusal for the form to show. A
 * lost answer reloads the list, which shows whether it was added.
 */
export async function add<Read>(
  list: List<Read>,
  network: string,
  name: string,
  screen: Screen<Read>,
): Promise<string | null> {
  const sent = await send(list, list.path, { network, name }, screen);
  return sent === "done" || sent === "lost" ? null : sent;
}

/** Removes an entry. True once it is gone, including when someone else removed it first. */
export async function remove<Read>(list: List<Read>, id: string, screen: Screen<Read>): Promise<boolean> {
  const status = await fetch(`${list.path}/${id}`, { method: "DELETE", credentials: "same-origin" }).then(
    (response) => response.status,
    () => null,
  );
  if (status === 401) {
    signIn();
    return false;
  }
  const gone = status === 204 || status === 404;
  if (!gone) screen.setNotice(status === null ? unconfirmed : unchanged);
  if (gone || status === null) await load(list, screen);
  return gone;
}

/** Removes every entry of a row together, such as Tailscale serve's two addresses. True once all are gone. */
export async function removeAll<Read>(list: List<Read>, ids: string[], screen: Screen<Read>): Promise<boolean> {
  const gone = await Promise.all(ids.map((id) => remove(list, id, screen)));
  return gone.every(Boolean);
}
