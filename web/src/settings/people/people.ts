/** Who has a profile, and the invite codes still open (ADR 0004). */
export type People = {
  /** The caller's own profile, including when workshop sign-in is optional. */
  you: string | null;
  people: Person[];
  invites: Invite[];
};

export type Person = {
  id: string;
  name: string;
  workshop_role: "admin" | "member";
  access_version: number;
  suspended: boolean;
  printer_ids: string[] | null;
  /** The providers this person signs in with. */
  sign_ins: string[];
  /** The passkeys on this profile, oldest first. */
  passkeys: Passkey[];
};

export type Passkey = {
  id: string;
  label: string;
  created_at: string;
  last_used_at: string | null;
};

/** An "Add a device" or recovery code. Shown once; only its hash is kept. */
export type NewCode = { code: string; expires_at: string | null };

/** A device or recovery code on screen: for whom, and the code. */
export type ShownCode = { for: "you" | string; made: NewCode };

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
export const lastProfile = "Keep at least one Admin who can sign in. Promote another person first.";
export const signInFirst = "Sign in to manage your profile.";
export const unreadCode = "The invite was made, but its code could not be shown. Withdraw it and make another.";
export const unreadDeviceCode = "The code was made, but it could not be shown. Make another.";
export const lastPasskey = "This is the last passkey on the profile. Remove the profile instead.";
export const badLabel = "A passkey's name needs 1 to 60 characters.";

export function signsInWith(person: Person): string {
  const count = person.passkeys.length;
  const ways = [...(count ? [count === 1 ? "a passkey" : `${count} passkeys`] : []), ...person.sign_ins];
  return ways.length ? `Signs in with ${ways.join(", ")}` : "No way to sign in";
}

export function passkeyLine(passkey: Passkey): string {
  const used = passkey.last_used_at ? `last used ${day(passkey.last_used_at)}` : "not used yet";
  return `Added ${day(passkey.created_at)} · ${used}`;
}

/** When a device or recovery code ends, to the minute: a device code lasts only ten. */
export function until(time: string): string {
  return new Date(time).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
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

/** The list without the person, passkey or invite `id`. */
export function without(list: People, id: string): People {
  return {
    ...list,
    people: list.people
      .filter((person) => person.id !== id)
      .map((person) => ({ ...person, passkeys: person.passkeys.filter((passkey) => passkey.id !== id) })),
    invites: list.invites.filter((open) => open.id !== id),
  };
}
