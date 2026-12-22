import { useEffect, useRef, useState } from "react";
import { Banner } from "../../ui";
import type { ProjectFile, ProjectHistory } from "../data/file-api";

export function projectFragment() {
  const [hash, kind, id] = /^#(model|revision|snapshot)-(.+)$/.exec(window.location.hash) ?? [];
  if (hash && kind && id) return { kind, id, anchor: hash.slice(1) };
  return undefined;
}

export type Fragment = ReturnType<typeof projectFragment>;

function followFragment(current: Fragment, next: Fragment, event: Event) {
  // Native notifications can arrive after the destination already mounted.
  // Trace explicitly dispatches a plain event to revisit the same revision.
  if (event instanceof window.HashChangeEvent && current?.anchor === next?.anchor) return current;
  return next;
}

export function useProjectFragment() {
  const [fragment, setFragment] = useState(projectFragment);
  useEffect(() => {
    function follow(event: Event) {
      const next = projectFragment();
      setFragment((current) => followFragment(current, next, event));
    }
    window.addEventListener("hashchange", follow);
    return () => window.removeEventListener("hashchange", follow);
  }, []);
  return fragment;
}

export function clearFragment(...kinds: string[]) {
  const fragment = projectFragment();
  if (!fragment || !kinds.includes(fragment.kind)) return;
  window.history.replaceState(window.history.state, "", window.location.pathname + window.location.search);
  window.dispatchEvent(new Event("hashchange"));
}

export function revisionFile(files: ProjectFile[], id: string) {
  return files.find((file) => file.revisions.some((revision) => revision.id === id));
}

function available({ kind, id }: NonNullable<Fragment>, history?: ProjectHistory) {
  if (kind === "model") return history?.models?.some((model) => model.id === id);
  if (kind === "revision") return history && !!revisionFile(history.files, id);
  return Number.isSafeInteger(history?.generation);
}

// A legacy history renders the revision rows without mounting the browser.
function useLegacyRevision(fragment: Fragment, history?: ProjectHistory) {
  const legacy = fragment?.kind === "revision" && !history?.models;
  useEffect(() => {
    if (legacy) document.getElementById(fragment.anchor)?.focus();
  }, [fragment, legacy]);
}

export function FragmentFeedback({ fragment, history }: { fragment: Fragment; history?: ProjectHistory | undefined }) {
  useLegacyRevision(fragment, history);
  if (!fragment || available(fragment, history)) return null;
  return <Unavailable key={fragment.anchor} kind={fragment.kind} />;
}

export function Unavailable({ kind }: { kind: string }) {
  const notice = useRef<HTMLDivElement>(null);
  useEffect(() => {
    notice.current?.focus();
  }, []);
  return (
    <div tabIndex={-1} ref={notice}>
      <Banner code={`${kind}_unavailable`}>This {kind} is unavailable.</Banner>
    </div>
  );
}
