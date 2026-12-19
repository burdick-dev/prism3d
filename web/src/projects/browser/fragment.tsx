import { useEffect, useRef, useState } from "react";
import { Banner } from "../../ui";
import type { ProjectFile, ProjectHistory } from "../data/file-api";

export function projectFragment() {
  const match = /^#(model|revision|snapshot)-(.+)$/.exec(window.location.hash);
  if (match) return { kind: match[1], id: match[2], anchor: match[0].slice(1) };
}

export type Fragment = ReturnType<typeof projectFragment>;

export function useProjectFragment() {
  const [fragment, setFragment] = useState(projectFragment);
  useEffect(() => {
    // Trace also sends hashchange to refocus the same revision.
    const follow = () => setFragment(projectFragment());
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

export function FragmentFeedback({ fragment, history }: { fragment: Fragment; history?: ProjectHistory }) {
  // A legacy history renders the revision rows without mounting the browser.
  const legacy = fragment?.kind === "revision" && !history?.models;
  useEffect(() => {
    if (legacy) document.getElementById(fragment.anchor)?.focus();
  }, [fragment, legacy]);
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
      <Banner>This {kind} is unavailable.</Banner>
    </div>
  );
}
