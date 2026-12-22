import { useRef, useState } from "react";
import {
  addProvider,
  changeProvider,
  type Kind,
  type Provider,
  type ProviderForm,
  type Providers,
  readProviders,
  removeProvider,
} from "./api";

/**
 * What the card shows: the list, the kinds to choose from, a form, a host to confirm, signing in with ChatGPT, or one
 * provider, with the one-time ChatGPT plan notice just after ChatGPT is connected.
 */
export type View =
  | { at: "list" }
  | { at: "choose" }
  | { at: "form"; kind: Kind; editing?: Provider | undefined; draft?: Draft }
  | { at: "confirm"; kind: Kind; editing?: Provider | undefined; draft: Draft }
  | { at: "chatgpt"; replacing?: Provider }
  | { at: "provider"; provider: Provider; checked: boolean; notice?: boolean };

export type Draft = { address: string; key: string };

const nothingSaved = "Nothing was saved.";
const failedRead = "Could not read the AI providers.";
const unreadSignIn = "The providers could not be read again. ChatGPT may have been connected meanwhile.";
const unread = "The check was stopped, and the providers could not be read again. The provider may have been saved.";

/** The host of `address` as it names it, with its port when it has one; null for no address. */
export function hostOf(address: string) {
  const url = URL.parse(address.trim());
  return url ? url.host : null;
}

/** The form as the server takes it; a confirmed host goes with the address it was confirmed for. */
function form(kind: Kind, draft: Draft, editing: Provider | undefined, confirming: boolean): ProviderForm {
  const sent = { key: draft.key.trim() || undefined, revision: editing?.updated_at };
  if (kind !== "openai_compatible") return sent;
  const address = draft.address.trim();
  return { ...sent, address, confirmed_host: confirmedHost(address, editing, confirming) };
}

/** The host just confirmed, or the one the provider keeps while its address stays. */
function confirmedHost(address: string, editing: Provider | undefined, confirming: boolean) {
  if (confirming) return hostOf(address) ?? undefined;
  return editing?.address === address ? (editing.confirmed_host ?? undefined) : undefined;
}

/** The provider being edited as the list now has it; null once it is gone. */
function refreshed(providers: Provider[], editing?: Provider) {
  return editing ? (providers.find(({ id }) => id === editing.id) ?? null) : undefined;
}

export function useProviders(initial: Providers) {
  const [saved, setSaved] = useState(initial);
  const [view, setView] = useState<View>({ at: "list" });
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<{ code: string; message: string } | null>(null);
  /** Shows `message`, or nothing for null; `code` names it for a test. */
  const setError = (message: string | null, code = "refused") =>
    setProblem(message === null ? null : { code, message });
  // True while the list may be out of date: a stopped check could not be followed by a read.
  const [stale, setStale] = useState(false);
  const checking = useRef<AbortController | null>(null);

  function show(next: View) {
    setError(null);
    setView(next);
  }

  function keep(provider: Provider) {
    setSaved((now) => ({ ...now, providers: [...now.providers.filter(({ id }) => id !== provider.id), provider] }));
  }

  /** Reads the list again; null when it could not be read, and the list may be out of date. */
  async function reread() {
    const current = await readProviders();
    setStale(!current.ok);
    if (!current.ok) return null;
    setSaved(current.data);
    return current.data.providers;
  }

  /**
   * After a stopped check: the list, or the provider being edited, as they are now. The check may have saved,
   * so the form is not shown again to save twice.
   */
  async function stopped(editing: Provider | undefined) {
    const providers = await reread();
    const now = providers && refreshed(providers, editing);
    show(now ? { at: "provider", provider: now, checked: false } : { at: "list" });
    if (providers === null) setError(unread, "unread");
  }

  /** After someone else changed the provider: the form again, with the draft, against the provider as it is now. */
  async function overtaken(kind: Kind, draft: Draft, editing: Provider | undefined, why: string) {
    const providers = await reread();
    if (providers === null) return setError(unread, "unread");
    const now = refreshed(providers, editing);
    if (!now) return show({ at: "list" });
    setView({ at: "form", kind, editing: now, draft });
    setError(why, "provider_changed");
  }

  async function settle(kind: Kind, draft: Draft, editing: Provider | undefined, aborted: boolean, result: Saving) {
    if (aborted) return stopped(editing);
    if (!result.ok) return refused(kind, draft, editing, result);
    keep(result.data);
    show({ at: "provider", provider: result.data, checked: true });
  }

  async function refused(kind: Kind, draft: Draft, editing: Provider | undefined, result: Refused) {
    if (result.code === "confirm_host") return show({ at: "confirm", kind, editing, draft });
    if (result.code === "provider_changed") return overtaken(kind, draft, editing, result.error);
    setView({ at: "form", kind, editing, draft });
    if (!result.status) return setError(result.error, "unreachable");
    setError(`${result.error} ${nothingSaved}`, result.code);
  }

  async function connect(kind: Kind, draft: Draft, editing?: Provider, confirming = false) {
    const controller = new AbortController();
    checking.current = controller;
    setPending(true);
    setError(null);
    const body = form(kind, draft, editing, confirming);
    const result = editing
      ? await changeProvider(editing.id, body, controller.signal)
      : await addProvider(kind, body, controller.signal);
    checking.current = null;
    // Nothing else can be saved until the outcome, a read after a stopped check included, is shown.
    await settle(kind, draft, editing, controller.signal.aborted, result);
    setPending(false);
  }

  /** Stops waiting for the check. A provider the server saved meanwhile shows up when the list is read again. */
  function stop() {
    checking.current?.abort();
  }

  /**
   * Opens Choose a provider from the list as the server has it now, so one another profile removed meanwhile can
   * be chosen again. If the list can't be read, the kinds are offered as last read; the server refuses a duplicate.
   */
  async function choose() {
    setPending(true);
    await reread();
    setPending(false);
    show({ at: "choose" });
  }

  /** Reads the list again after a stopped check could not. */
  async function retry() {
    setPending(true);
    const providers = await reread();
    setPending(false);
    setError(providers === null ? failedRead : null, "read_failed");
  }

  async function remove(provider: Provider) {
    setPending(true);
    setError(null);
    const result = await removeProvider(provider.id);
    setPending(false);
    if (!result.ok && result.status !== 404) return setError(result.error, result.code);
    setSaved((now) => ({ ...now, providers: now.providers.filter(({ id }) => id !== provider.id) }));
    show({ at: "list" });
  }

  /** Clears a refusal once the person changes what was refused, or starts again. */
  function edited() {
    setError(null);
  }

  const chatgpt = signingIn({ keep, show, reread, setError });
  const shown = { error: problem?.message ?? null, errorCode: problem?.code };
  return { saved, view, pending, ...shown, stale, show, connect, stop, choose, retry, remove, edited, ...chatgpt };
}

type Card = {
  keep: (provider: Provider) => void;
  show: (next: View) => void;
  reread: () => Promise<Provider[] | null>;
  setError: (error: string | null, code?: string) => void;
};

/** ChatGPT as `providers` have it now; null while it is still what the sign-in started from. */
function signInOutcome(providers: Provider[], replacing: Provider | undefined): View | null {
  const now = providers.find(({ kind }) => kind === "chatgpt");
  if (now?.id === replacing?.id && now?.updated_at === replacing?.updated_at) return null;
  return now ? { at: "provider", provider: now, checked: false } : { at: "list" };
}

/** How the card follows signing in with ChatGPT. */
function signingIn({ keep, show, reread, setError }: Card) {
  return {
    /** ChatGPT signed in: connected, with the plan notice the first time, or its sign-in replaced. */
    signedIn(provider: Provider, replacing: Provider | undefined) {
      keep(provider);
      show({ at: "provider", provider, checked: true, notice: replacing === undefined });
    },
    /**
     * After a stopped sign-in, which the server may have saved meanwhile, or one refused because ChatGPT changed:
     * ChatGPT as it is now, unless it is still what the sign-in started from. True when the provider or list is shown.
     */
    async settledSignIn(replacing: Provider | undefined, why?: string) {
      const providers = await reread();
      if (providers === null) {
        setError(unreadSignIn, "unread");
        return false;
      }
      const next = signInOutcome(providers, replacing);
      if (next === null) return false;
      show(next);
      if (why) setError(why, "provider_changed");
      return true;
    },
  };
}

type Saving = Awaited<ReturnType<typeof addProvider>>;
type Refused = Extract<Saving, { ok: false }>;
