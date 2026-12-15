/** Who has a profile, and the invite codes still open (ADR 0004). */
export type People = {
  /** The caller's own profile, or null while sign-in is off. */
  you: string | null;
  people: Person[];
  invites: Invite[];
};

export type Person = {
  id: string;
  name: string;
  /** The providers this person signs in with. */
  sign_ins: string[];
};

export type Invite = {
  id: string;
  created_at: string;
  expires_at: string;
};

/** A new invite. Its code is shown once; only its hash is kept. */
export type NewInvite = Invite & { code: string };

export const unread = "People could not be read. Reload to try again.";
export const unchanged = "Nothing was changed. Try again.";
export const unconfirmed =
  "The connection dropped, so the change could not be confirmed. The list shows what was saved.";
export const lastProfile = "No one else could sign in after this. Invite someone before removing it.";
export const signInFirst = "Turn on Require sign-in to invite or remove people.";
export const unreadCode = "The invite was made, but its code could not be shown. Withdraw it and make another.";

export function signsInWith(person: Person): string {
  return person.sign_ins.length ? `Signs in with ${person.sign_ins.join(", ")}` : "No sign-in linked";
}

export function day(time: string): string {
  return new Date(time).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

export function inviteLine(invite: Invite): string {
  return `Made ${day(invite.created_at)} · ends ${day(invite.expires_at)}`;
}

/**
 * What a remove or withdraw answered: done, signed out, refused because no one else could sign
 * in, failed, or unknown because no answer arrived.
 */
export type Outcome = "done" | "unauthorized" | "last" | "failed" | "unconfirmed";

export function outcome(status: number | null): Outcome {
  if (status === null) return "unconfirmed";
  if (status === 204 || status === 404) return "done";
  if (status === 401) return "unauthorized";
  if (status === 409) return "last";
  return "failed";
}

/** A new code stays on screen only while its invite is still open. */
export function stillOpen(shown: NewInvite | null, list: People): NewInvite | null {
  return shown && list.invites.some((open) => open.id === shown.id) ? shown : null;
}

/** The list without the person or invite `id`. */
export function without(list: People, id: string): People {
  return {
    ...list,
    people: list.people.filter((person) => person.id !== id),
    invites: list.invites.filter((open) => open.id !== id),
  };
}
