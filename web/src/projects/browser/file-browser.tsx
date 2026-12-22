import { useId, useState } from "react";
import { duplicateNames, type Entry, groups } from "./catalog";
import type { useBrowser } from "./use-browser";
import "./file-browser.css";

type Browser = ReturnType<typeof useBrowser>;

export function FileBrowser({ browser }: { browser: Browser }) {
  const { paths, matches, entries, folders, reset, filters } = browser;
  const filtered = Object.values(filters).some(Boolean);
  return (
    <nav className="file-browser" aria-label="File browser">
      <div className="browser-toolbar">
        <div className="project-result-heading">
          <strong>File browser</strong>
          <button type="button" className="browse-all" onClick={reset}>
            All files
          </button>
        </div>
        <BrowserFilters browser={browser} />
        {paths && <GroupSwitch browser={browser} />}
      </div>
      <div className="browser-index">
        {groups(matches, folders).map(([key, group]) => (
          <FileGroup key={key} {...group} browser={browser} />
        ))}
        {!matches.length && <p role="status">No matching files</p>}
      </div>
      {filtered && (
        <div className="browser-footer">
          <span role="status">
            {matches.length} of {entries.length} files
          </span>
          <button type="button" className="browse-all" onClick={reset}>
            Clear filters
          </button>
        </div>
      )}
    </nav>
  );
}

function GroupSwitch({ browser }: { browser: Browser }) {
  const { folders, setFolders } = browser;
  return (
    <fieldset aria-label="Group files by" className="browser-mode">
      <button type="button" aria-pressed={!folders} onClick={() => setFolders(false)}>
        Models
      </button>
      <button type="button" aria-pressed={folders} onClick={() => setFolders(true)}>
        Folders
      </button>
    </fieldset>
  );
}

function BrowserFilters({ browser }: { browser: Browser }) {
  const { filters, filter } = browser;
  const kinds = [...new Set(browser.entries.map((entry) => entry.file.kind))].sort();
  return (
    <>
      <input
        type="search"
        aria-label="Find files"
        placeholder="Find files, models or paths"
        value={filters.query}
        onChange={(event) => filter({ query: event.currentTarget.value })}
      />
      <div className="browser-filters">
        <button type="button" aria-pressed={filters.pinned} onClick={() => filter({ pinned: !filters.pinned })}>
          Pinned
        </button>
        <button type="button" aria-pressed={filters.branched} onClick={() => filter({ branched: !filters.branched })}>
          Branched
        </button>
        <details>
          <summary>{filters.kind || "Type"}</summary>
          <div className="browser-kinds">
            {kinds.map((kind) => (
              <button
                type="button"
                key={kind}
                aria-pressed={filters.kind === kind}
                onClick={() => filter({ kind: filters.kind === kind ? "" : kind })}
              >
                {kind}
              </button>
            ))}
          </div>
        </details>
      </div>
    </>
  );
}

function FileGroup({ label, entries, browser }: { label: string; entries: Entry[]; browser: Browser }) {
  const title = useId();
  const [collapsed, setCollapsed] = useState(false);
  const named = entries.map((entry) => ({ entry, name: displayName(entry, browser.folders) }));
  const duplicates = duplicateNames(named.map(({ name }) => name));
  return (
    <fieldset aria-labelledby={title}>
      <button
        type="button"
        className="browser-group"
        aria-expanded={!collapsed}
        onClick={() => setCollapsed(!collapsed)}
      >
        <span aria-hidden="true">{collapsed ? "▸" : "▾"}</span>
        <span id={title}>{label}</span>
        <span aria-hidden="true">{entries.length}</span>
      </button>
      {!collapsed &&
        named.map(({ entry, name }) => (
          <FileButton
            key={entry.file.id}
            browser={browser}
            entry={entry}
            name={name}
            detail={duplicates.has(name) ? (entry.path ?? entry.file.id) : undefined}
          />
        ))}
    </fieldset>
  );
}

function displayName(entry: Entry, folders: boolean) {
  if (!folders || !entry.path) return entry.name;
  return entry.path.slice(entry.path.lastIndexOf("/") + 1);
}

function FileButton({
  browser,
  entry,
  name,
  detail,
}: {
  browser: Browser;
  entry: Entry;
  name: string;
  detail?: string | undefined;
}) {
  const { file } = entry;
  const facts = [file.kind, `r${file.revisions.length}`, entry.pinned && "pinned", entry.branched && "branched"];
  return (
    <button
      type="button"
      className="browser-entry"
      aria-pressed={browser.choice?.file.id === file.id}
      onClick={() => browser.select(file.id)}
    >
      <span className="browser-icon" aria-hidden="true">
        <svg
          aria-hidden="true"
          width="17"
          height="20"
          viewBox="0 0 17 20"
          fill="none"
          stroke="currentColor"
          strokeLinejoin="round"
        >
          <path d="M2 1h8l5 5v13H2zM10 1v5h5M5 10h7m-7 4h5" />
        </svg>
      </span>
      <span>
        <strong>{name}</strong>
        <small>{facts.filter(Boolean).join(" · ")}</small>
        {detail && <small>{detail}</small>}
      </span>
    </button>
  );
}
