import { useState } from "react";
import {
  type Connection,
  type ConnectionInput,
  type Result,
  readConnection,
  saveConnection,
  testConnection,
} from "./api";

type Action = "test" | "save";
type Feedback = { error?: string; success?: string };
type Check = "untested" | "connected" | "failed";

function normalizeUrl(value: string) {
  const url = URL.parse(value.trim());
  if (!url || !["http:", "https:"].includes(url.protocol) || url.username || url.password || /[?#]/.test(url.href)) {
    return null;
  }
  return url.href.replace(/\/+$/, "");
}

export function useConnection(initial: Connection) {
  const [saved, setSaved] = useState(initial);
  const [draft, setDraft] = useState<Required<ConnectionInput> | null>(null);
  const [check, setCheck] = useState<Check>("untested");
  const [pending, setPending] = useState<Action | null>(null);
  const [feedback, setFeedback] = useState<Feedback>({});
  const savedUrl = saved.token_saved ? saved.url : null;
  const address = draft ? normalizeUrl(draft.url) : savedUrl;
  const reuseToken = savedUrl !== null && address === savedUrl;

  function edit() {
    setFeedback({});
    setDraft({ url: saved.url ?? "", token: "" });
  }

  function change(next: Required<ConnectionInput>) {
    setFeedback({});
    setDraft(next);
  }

  function cancel() {
    setFeedback({});
    setDraft(null);
  }

  async function refuse(body: ConnectionInput, failure: Extract<Result<never>, { ok: false }>) {
    let { error } = failure;
    // Only reuse can conflict with the saved pair; an explicit save can also conflict with power bindings.
    if (body.token === undefined && failure.status === 409) {
      setCheck("failed");
      const current = await readConnection();
      if (current.ok) setSaved(current.data);
      else error = `${error} ${current.error}`;
    }
    setFeedback({ error });
  }

  async function save(body: ConnectionInput) {
    const result = await saveConnection(body);
    if (!result.ok) return refuse(body, result);
    setSaved(result.data);
    setDraft(null);
    setCheck("connected");
    setFeedback({ success: "Connection saved." });
  }

  async function test(body: ConnectionInput) {
    const result = await testConnection(body);
    if (!draft) setCheck(result.ok ? "connected" : "failed");
    if (!result.ok) return refuse(body, result);
    const success = draft ? "Connection test passed. Changes are not saved yet." : "Connection test passed.";
    setFeedback({ success });
  }

  async function run(action: Action) {
    if (pending) return;
    const token = draft?.token.trim();
    if (!address) {
      setFeedback({ error: "Enter an HTTP or HTTPS Home Assistant URL without credentials, a query, or a fragment." });
      return;
    }
    if (!token && !reuseToken) {
      setFeedback({ error: "Enter a Home Assistant access token." });
      return;
    }
    const body = token ? { url: address, token } : { url: address };
    setPending(action);
    setFeedback({});
    await (action === "save" ? save(body) : test(body));
    setPending(null);
  }

  return {
    savedUrl,
    address,
    check,
    canBrowse: savedUrl !== null && check !== "failed",
    draft,
    reuseToken,
    pending,
    feedback,
    edit,
    change,
    cancel,
    run,
  };
}
