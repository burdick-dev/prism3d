import type { Mutation, Resource } from "@prism3d/shared/runtime";
import { host, json, listOf, record, SettingsReadError, text } from "./session";

interface Provider {
  readonly id: string;
  readonly name: string;
  readonly protocol: string;
}

export interface Read {
  readonly required: boolean;
  readonly passkeys: boolean;
  readonly providers: readonly Provider[];
}

function provider(value: unknown): value is Provider {
  return record(value) && text(value["id"]) && text(value["name"]) && text(value["protocol"]);
}

export const policy: Resource<Read> = {
  owner: host,
  key: ["sign-in-policy"],
  async read({ request }) {
    const responses = await Promise.all(
      ["sign-in-policy", "identity-providers", "sign-in"].map((path) => request(path)),
    );
    if (responses.some(({ status }) => status === 401)) throw new SettingsReadError(401);
    const failed = responses.find(({ ok }) => !ok);
    if (failed) throw new SettingsReadError(failed.status);
    const [policy, providers, choices] = await Promise.all(responses.map(json));
    if (
      !record(policy) ||
      typeof policy["required"] !== "boolean" ||
      !record(choices) ||
      typeof choices["passkeys"] !== "boolean" ||
      !listOf(providers, provider)
    ) {
      throw new Error("Invalid sign-in settings");
    }
    return { required: policy["required"], passkeys: choices["passkeys"], providers };
  },
};

type Toggle = "saved" | "unauthorized" | "conflict" | "failed";

export const savePolicy: Mutation<Read, Toggle> = {
  owner: host,
  record: () => policy.key,
  async write(current, { request }) {
    const response = await request("sign-in-policy", {
      method: "POST",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify({ required: !current.required }),
    }).catch(() => null);
    if (response?.status === 204) return "saved";
    if (response?.status === 401 || response?.status === 403) return "unauthorized";
    if (response?.status === 409) return "conflict";
    return "failed";
  },
  effects(result, current, cache) {
    if (result === "saved") cache.replace(policy, { ...current, required: !current.required });
  },
};

export const needPasskeys = "Passkeys need this workshop at an https address with a domain name, or at localhost.";

export function requireText({ required, passkeys }: Read, standalone: boolean) {
  if (required) return "On. Everyone signs in with a passkey or a provider.";
  if (!passkeys) return needPasskeys;
  return standalone
    ? "Off. Guests can view inventory without signing in."
    : "Off. Guests can view Printers and Filament without signing in.";
}
