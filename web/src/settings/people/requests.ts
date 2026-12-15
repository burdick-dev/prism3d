import { loginPath } from "../../sign-in/flow";
import {
  lastProfile,
  type NewInvite,
  type Outcome,
  outcome,
  type People,
  unchanged,
  unconfirmed,
  unread,
  unreadCode,
} from "./people";

const signIn = () => window.location.assign(loginPath("/settings"));

/** What the people section shows, and how a request changes it. */
export type Screen = {
  show: (list: People) => void;
  setError: (error: string | null) => void;
  setNotice: (notice: string) => void;
  setCreated: (created: NewInvite) => void;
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

const notices: Partial<Record<Outcome, string>> = {
  last: lastProfile,
  failed: unchanged,
  unconfirmed,
};

/** Removes a profile or withdraws an invite, by its id at `path`. True once it is gone. */
export async function remove(path: string, screen: Screen): Promise<boolean> {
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
