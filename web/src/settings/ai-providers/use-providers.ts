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

/** What the card shows: the list, the kinds to choose from, a form, a host to confirm, or one provider. */
export type View =
  | { at: "list" }
  | { at: "choose" }
  | { at: "form"; kind: Kind; editing?: Provider; draft?: Draft }
  | { at: "confirm"; kind: Kind; editing?: Provider; draft: Draft }
  | { at: "provider"; provider: Provider; checked: boolean };

export type Draft = { address: string; key: string };

const nothingSaved = "Nothing was saved.";

/** The host of `address` as it names it, with its port when it has one; null for no address. */
export function hostOf(address: string) {
  const url = URL.parse(address.trim());
  return url ? url.host : null;
}

export function useProviders(initial: Providers) {
  const [saved, setSaved] = useState(initial);
  const [view, setView] = useState<View>({ at: "list" });
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const checking = useRef<AbortController | null>(null);

  function show(next: View) {
    setError(null);
    setView(next);
  }

  async function reread() {
    const current = await readProviders();
    if (current.ok) setSaved(current.data);
  }

  function keep(provider: Provider) {
    const others = saved.providers.filter(({ id }) => id !== provider.id);
    setSaved({ ...saved, providers: [...others, provider] });
  }

  /** The form as the server takes it; a confirmed host goes with the address it was confirmed for. */
  function form(kind: Kind, draft: Draft, editing: Provider | undefined, confirming: boolean): ProviderForm {
    const key = draft.key.trim() || undefined;
    if (kind !== "openai_compatible") return { key };
    const address = draft.address.trim();
    const kept = editing?.address === address ? editing.confirmed_host : null;
    const confirmed = confirming ? hostOf(address) : kept;
    return { address, confirmed_host: confirmed ?? undefined, key };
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
    setPending(false);
    if (controller.signal.aborted) return reread();
    if (result.ok) {
      keep(result.data);
      return show({ at: "provider", provider: result.data, checked: true });
    }
    if (result.code === "confirm_host") return show({ at: "confirm", kind, editing, draft });
    setView({ at: "form", kind, editing, draft });
    setError(result.status ? `${result.error} ${nothingSaved}` : result.error);
  }

  /** Stops waiting for the check. A provider the server saved meanwhile shows up when the list is read again. */
  function stop() {
    checking.current?.abort();
  }

  async function remove(provider: Provider) {
    setPending(true);
    const result = await removeProvider(provider.id);
    setPending(false);
    if (!result.ok && result.status !== 404) return setError(result.error);
    setSaved({ ...saved, providers: saved.providers.filter(({ id }) => id !== provider.id) });
    show({ at: "list" });
  }

  /** Clears a refusal once the person changes what was refused. */
  function edited() {
    setError(null);
  }

  return { saved, view, pending, error, show, connect, stop, remove, edited };
}
