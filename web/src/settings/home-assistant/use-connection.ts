import { useContext, useState } from "react";
import { DialogVisibility } from "../../dialog-visibility";
import type { SavedConnectionStatus } from "../saved-connection";
import { type ConnectionInput, isConnectionChanged } from "./api";
import { useSavedConnection } from "./use-saved-connection";

type Draft = { url: string; token: string; replacing: boolean };
const emptyDraft: Draft = { url: "", token: "", replacing: false };
/** What stopped an edit: the words shown, and a code naming which failure they stand for. */
type Problem = { code: string; message: string };
const unchecked: SavedConnectionStatus = { state: "unchecked" };

function normalizeUrl(value: string) {
  const url = URL.parse(value.trim());
  if (!url || !["http:", "https:"].includes(url.protocol) || url.username || url.password || /[?#]/.test(url.href)) {
    return null;
  }
  return url.href.replace(/\/+$/, "");
}

function draftInput(address: string | null, draft: Draft, keep: boolean): ConnectionInput | Problem {
  if (!address) {
    const message = "Enter an HTTP or HTTPS Home Assistant URL without credentials, a query, or a fragment.";
    return { code: "url_invalid", message };
  }
  if (keep && !draft.replacing) return { url: address };
  const token = draft.token.trim();
  return token ? { url: address, token } : { code: "token_missing", message: "Enter a Home Assistant access token." };
}

/** A refused request as a problem: the server's code when it sent one, else the action that failed. */
function refused(result: { error: string; code?: string | undefined }, fallback: string): Problem {
  return { code: result.code ?? fallback, message: result.error };
}

export function useConnection() {
  const visible = useContext(DialogVisibility);
  const remote = useSavedConnection(visible);
  const { saved, readError, pending, perform } = remote;
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(emptyDraft);
  const [error, setError] = useState<Problem>();
  const [completed, setCompleted] = useState<"saved" | "removed">();
  const savedUrl = saved?.token_saved ? saved.url : null;
  const status = saved?.status ?? unchecked;
  const address = normalizeUrl(draft.url);
  const canKeep = savedUrl !== null && (!address || address === normalizeUrl(savedUrl));

  function change(next: Draft) {
    setError(undefined);
    setDraft(next);
  }

  function finish(next: typeof completed) {
    change(emptyDraft);
    setEditing(false);
    setCompleted(next);
  }

  return {
    visible,
    saved,
    savedUrl,
    readError,
    refresh: remote.refresh,
    pending,
    status,
    draft,
    editing,
    address,
    canKeep,
    error,
    completed,
    change,
    edit() {
      change({ ...emptyDraft, url: savedUrl ?? "" });
      setCompleted(undefined);
      setEditing(true);
    },
    cancel: () => finish(undefined),
    save() {
      const body = draftInput(address, draft, canKeep);
      if ("code" in body) return setError(body);
      perform("save", async () => {
        setError(undefined);
        setCompleted(undefined);
        const result = await remote.save(body);
        if (result.ok) finish("saved");
        else setError(refused(result, "save_failed"));
      });
    },
    test() {
      if (!savedUrl) return;
      perform("test", async () => {
        setError(undefined);
        setCompleted(undefined);
        const result = await remote.test(savedUrl);
        if (!result.ok) setError(refused(result, "test_failed"));
      });
    },
    remove(revision: string, onConflict: () => void, onFailure: (error: string) => void) {
      perform("remove", async () => {
        setError(undefined);
        setCompleted(undefined);
        const result = await remote.remove(revision);
        if (result.ok) finish("removed");
        else if (isConnectionChanged(result)) {
          setError(refused(result, "connection_changed"));
          onConflict();
        } else onFailure(result.error);
      });
    },
  };
}
