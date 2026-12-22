import { type Dispatch, type RefObject, useContext, useEffect, useRef, useState } from "react";
import { DialogVisibility } from "../../dialog-visibility";
import { type defaultProviderOptions, providerRowId } from "./default-provider-options";
import type { useEditor } from "./use-editor";

type Mode = "list" | "entry" | "linked" | "summary" | "picker";
type FocusRequest = { provider?: string | undefined } | null;
const linked = () => window.location.hash === "#discover-default-provider";

export function useDefaultProvider(
  { current, first }: ReturnType<typeof defaultProviderOptions>,
  loadingEngines: boolean,
  editor: ReturnType<typeof useEditor>,
) {
  const visible = useContext(DialogVisibility);
  const [mode, setMode] = useState<Mode>(() => (linked() ? "linked" : "list"));
  const [choice, choose] = useState<string | null>();
  const draft = choice === undefined ? (current?.id ?? null) : choice;
  const opener = useRef<HTMLButtonElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const focus = useRef<FocusRequest>(linked() ? {} : null);
  const ownsOperation = editor.action === "set_default_provider";
  const saving = ownsOperation && editor.busy;
  const feedback = ownsOperation ? editor.feedback : undefined;
  const view = providerView(mode, current, first, loadingEngines);
  useDefaultProviderLink(mode, setMode, focus);
  useDefaultProviderFocus(view, visible, { focus, opener, heading });

  function go(next: Mode, provider?: string) {
    if (editor.busy) return;
    if (ownsOperation) editor.clear();
    focus.current = { provider };
    choose(undefined);
    setMode(next);
  }

  async function save(provider: string | null) {
    const saved = await editor.save({ action: "set_default_provider", default_provider: provider });
    if (saved) setMode("summary");
    // Also restore focus after a rejected write or a clear from the summary.
    if (visible && heading.current?.closest("[hidden]") === null) heading.current.focus();
  }

  return { view, opener, heading, draft, choose, go, save, busy: editor.busy, saving, feedback };
}

function providerView(
  mode: Mode,
  current: ReturnType<typeof defaultProviderOptions>["current"],
  first: ReturnType<typeof defaultProviderOptions>["first"],
  loadingEngines: boolean,
) {
  switch (mode) {
    case "entry":
      return openingView(current, loadingEngines, current?.usable === true);
    case "linked":
      return openingView(current, loadingEngines, !current && Boolean(first));
    default:
      return mode;
  }
}

function openingView(current: ReturnType<typeof defaultProviderOptions>["current"], loading: boolean, pick: boolean) {
  if (loading && (!current || current.id === "searxng")) return "loading";
  return pick ? "picker" : "summary";
}

function useDefaultProviderLink(mode: Mode, setMode: Dispatch<Mode>, focus: RefObject<FocusRequest>) {
  useEffect(() => {
    if (mode !== "list") return;
    function followLink() {
      if (!linked()) return;
      focus.current = {};
      setMode("linked");
    }
    window.addEventListener("hashchange", followLink);
    return () => window.removeEventListener("hashchange", followLink);
  }, [mode, setMode, focus]);
}

function useDefaultProviderFocus(
  view: ReturnType<typeof providerView>,
  visible: boolean,
  {
    focus,
    opener,
    heading,
  }: {
    focus: RefObject<FocusRequest>;
    opener: RefObject<HTMLButtonElement | null>;
    heading: RefObject<HTMLHeadingElement | null>;
  },
) {
  useEffect(() => {
    if (!visible || !focus.current) return;
    if (view === "list") {
      openProvider(focus.current.provider, opener.current);
    } else {
      heading.current?.focus();
    }
    focus.current = null;
  }, [view, visible, focus, opener, heading]);
}

function openProvider(provider: string | undefined, opener: HTMLButtonElement | null) {
  const row = provider ? document.getElementById(providerRowId(provider)) : null;
  const action = row?.querySelector<HTMLButtonElement>("button:not(:disabled)");
  const target = action ?? row?.querySelector<HTMLElement>("a[href], [tabindex='-1']") ?? opener;
  target?.focus();
  action?.click();
}
