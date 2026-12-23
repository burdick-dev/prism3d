import type { Resource } from "@prism3d/shared/runtime";
import { host, json, listOf, nullableText, record, SettingsReadError, text } from "../sign-in/session";

export interface Passkey {
  readonly id: string;
  readonly label: string;
  readonly created_at: string;
  readonly last_used_at: string | null;
}

export interface Person {
  readonly id: string;
  readonly name: string;
  readonly workshop_role: "admin" | "member";
  readonly suspended: boolean;
  readonly access_version: number;
  readonly printer_ids: readonly string[] | null;
  readonly sign_ins: readonly string[];
  readonly passkeys: readonly Passkey[];
}

export interface Invite {
  readonly id: string;
  readonly created_at: string;
  readonly expires_at: string;
}

export interface NewInvite extends Invite {
  readonly code: string;
}

export interface PersonalCode {
  readonly code: string;
  readonly expires_at: string | null;
}

export interface Roster {
  readonly you: string;
  readonly people: readonly Person[];
  readonly invites: readonly Invite[];
}

function passkey(value: unknown): value is Passkey {
  return (
    record(value) &&
    text(value["id"]) &&
    text(value["label"]) &&
    text(value["created_at"]) &&
    nullableText(value["last_used_at"])
  );
}

function person(value: unknown): value is Person {
  if (!record(value)) return false;
  const role = value["workshop_role"];
  const printers = value["printer_ids"];
  return (
    text(value["id"]) &&
    text(value["name"]) &&
    (role === "admin" || role === "member") &&
    typeof value["suspended"] === "boolean" &&
    Number.isSafeInteger(value["access_version"]) &&
    (printers === null || listOf(printers, text)) &&
    listOf(value["sign_ins"], text) &&
    listOf(value["passkeys"], passkey)
  );
}

function invite(value: unknown): value is Invite {
  return record(value) && text(value["id"]) && text(value["created_at"]) && text(value["expires_at"]);
}

export function newInvite(value: unknown): value is NewInvite {
  return record(value) && text(value["code"]) && invite(value);
}

export function personalCode(value: unknown): value is PersonalCode {
  return record(value) && text(value["code"]) && nullableText(value["expires_at"]);
}

export const roster: Resource<Roster> = {
  owner: host,
  key: ["people"],
  async read({ request, session }) {
    const response = await request("people");
    if (!response.ok) throw new SettingsReadError(response.status);
    const value = await json(response);
    if (!record(value) || !listOf(value["people"], person) || !listOf(value["invites"], invite)) {
      throw new Error("Invalid people list");
    }
    if (session.access.role === "guest" || value["you"] !== session.access.profile) throw new SettingsReadError(401);
    // Other profiles' sign-in methods do not belong in this element or its cached record.
    const you = session.access.profile;
    const people = value["people"].filter((person) => session.access.role === "admin" || person.id === you);
    return {
      you,
      people: people.map((person) => (person.id === you ? person : { ...person, sign_ins: [], passkeys: [] })),
      invites: session.access.role === "admin" ? value["invites"] : [],
    };
  },
};

export const day = (time: string) =>
  new Date(time).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });

export const until = (time: string) =>
  new Date(time).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

export function signsInWith(person: Person) {
  const count = person.passkeys.length;
  const ways = [...(count ? [count === 1 ? "a passkey" : `${count} passkeys`] : []), ...person.sign_ins];
  return ways.length ? `Signs in with ${ways.join(", ")}` : "No way to sign in";
}
