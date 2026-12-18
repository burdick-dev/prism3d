import { useEffect, useEffectEvent, useLayoutEffect, useMemo, useState } from "react";
import type { ProjectFile } from "../data/file-api";
import { type Catalog, catalog, emptyFilters, type Filters, filterFiles, publishedPaths } from "./catalog";

function revisionFragment() {
  return window.location.hash.startsWith("#revision-") ? window.location.hash.slice(1) : "";
}

function clearFragment() {
  if (!revisionFragment()) return;
  window.history.replaceState(window.history.state, "", window.location.pathname + window.location.search);
}

function usePendingFocus() {
  const [target, setTarget] = useState("");
  useLayoutEffect(() => {
    if (!target) return;
    document.getElementById(target)?.focus();
    setTarget("");
  }, [target]);
  return setTarget;
}

// An input, output or trace link can point outside the current selection.
// Reveal the exact revision before focusing it, including on Back/Forward.
function useRevisionLinks(files: ProjectFile[], reveal: (id: string) => void) {
  const setTarget = usePendingFocus();
  const follow = useEffectEvent(() => {
    const hash = revisionFragment();
    if (!hash) return;
    const row = document.getElementById(hash);
    if (row) return row.focus();
    const id = hash.slice("revision-".length);
    const file = files.find((item) => item.revisions.some((revision) => revision.id === id));
    if (!file) return;
    reveal(file.id);
    setTarget(hash);
  });
  useEffect(() => {
    // A fresh query result is not a navigation. Do not steal keyboard focus.
    follow();
    window.addEventListener("hashchange", follow);
    return () => window.removeEventListener("hashchange", follow);
  }, []);
}

export function useBrowser(props: Catalog) {
  const { files, models, directory, project } = props;
  const [filters, setFilters] = useState(emptyFilters);
  const [selected, setSelected] = useState<{ id: string; latest: boolean }>();
  const [folders, setFolders] = useState(false);
  const paths = useMemo(() => publishedPaths({ files, directory, project }), [files, directory, project]);
  const entries = useMemo(() => catalog({ files, models }, paths), [files, models, paths]);
  const matches = filterFiles(entries, filters);
  const choice = matches.find(({ file }) => file.id === selected?.id);
  const visible = choice ? [choice.file] : matches.map((entry) => entry.file);

  function filter(update: Partial<Filters>) {
    clearFragment();
    setSelected(undefined);
    setFilters((current) => ({ ...current, ...update }));
  }

  function select(id: string) {
    clearFragment();
    setSelected({ id, latest: true });
  }

  function expand(id: string) {
    setSelected({ id, latest: false });
  }

  useRevisionLinks(files, (id) => {
    setFilters(emptyFilters);
    expand(id);
  });
  return {
    entries,
    paths,
    filters,
    filter,
    matches,
    visible,
    choice,
    latest: !!choice && selected?.latest,
    expand,
    select,
    folders: !!paths && folders,
    setFolders,
    reset: () => filter(emptyFilters),
  };
}
