import { useEffect, useEffectEvent, useLayoutEffect, useMemo, useState } from "react";
import type { ProjectFile } from "../data/file-api";
import { type Catalog, catalog, emptyFilters, type Filters, filterFiles, publishedPaths } from "./catalog";
import { clearFragment, type Fragment, revisionFile } from "./fragment";

function usePendingFocus() {
  const [target, setTarget] = useState("");
  useLayoutEffect(() => {
    if (!target) return;
    document.getElementById(target)?.focus();
    setTarget("");
  }, [target]);
  return setTarget;
}

// A model or revision may be hidden by the current selection or filters.
function useFileLinks(fragment: Fragment, files: ProjectFile[], reveal: (id?: string) => void) {
  const setTarget = usePendingFocus();
  const follow = useEffectEvent(({ kind, id, anchor }: NonNullable<Fragment>) => {
    const row = kind === "revision" && document.getElementById(anchor);
    if (row) return row.focus();
    // A model needs its whole group, and a missing save must not leave
    // another file selected as if it were the requested revision.
    reveal(kind === "revision" ? revisionFile(files, id)?.id : undefined);
    setTarget(anchor);
  });
  useEffect(() => {
    // A fresh query result is not a navigation. Do not steal keyboard focus.
    if (fragment && fragment.kind !== "snapshot") follow(fragment);
  }, [fragment]);
}

export function useBrowser(props: Catalog, fragment: Fragment) {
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
    clearFragment("model", "revision");
    setSelected(undefined);
    setFilters((current) => ({ ...current, ...update }));
  }

  function select(id: string) {
    clearFragment("model", "revision");
    setSelected({ id, latest: true });
  }

  function expand(id: string) {
    setSelected({ id, latest: false });
  }

  useFileLinks(fragment, files, (id) => {
    setFilters(emptyFilters);
    setSelected(id ? { id, latest: false } : undefined);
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
