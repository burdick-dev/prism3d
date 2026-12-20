import { type ReactNode, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Button } from "../ui";
import { listingTitle, type SearchResult } from "./data/api";
import { useImportDownload } from "./library/import-download";
import { type Bookmark, WORKSPACE } from "./location";
import { ModelDetails } from "./model-details";
import { ProjectLink } from "./project-link";
import { ResultThumbnail } from "./result-thumbnail";
import "./result-card.css";

type ResultProps = {
  result: SearchResult;
  canImport: boolean;
  provider: string;
  community: string;
};

export function ResultCard({ result, canImport, provider, community }: ResultProps) {
  const title = useId();
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const download = useImportDownload(result);
  const actions = <ResultActions title={result.title} url={result.url} importAction={canImport && download.action} />;

  function dismiss() {
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }

  return (
    <article className="card project-result" aria-labelledby={title}>
      <div className="project-result-main">
        <ResultThumbnail src={result.thumbnail_url} />
        <p className="project-label">{sourceLabel(result)}</p>
        <h3 id={title}>
          <button type="button" ref={trigger} aria-haspopup="dialog" onClick={() => setOpen(true)}>
            {listingTitle(result)}
          </button>
        </h3>
        {result.snippet ? <p className="project-snippet">{result.snippet}</p> : null}
      </div>
      {actions}
      {open &&
        createPortal(
          <ModelDetails result={result} provider={provider} community={community} dismiss={dismiss}>
            {actions}
          </ModelDetails>,
          document.body,
        )}
      {download.dialog}
    </article>
  );
}

function sourceLabel({ domain, engine_count = 1 }: SearchResult) {
  return engine_count > 1 ? `${domain} · Found by ${engine_count} engines` : domain;
}

export async function copySourceStatus(copy: () => Promise<void>) {
  try {
    await copy();
    return "Source link copied.";
  } catch {
    return "Could not copy the source link.";
  }
}

function ResultActions({ title, url, importAction }: Bookmark & { importAction: ReactNode }) {
  const [copyStatus, setCopyStatus] = useState("");
  async function copy() {
    setCopyStatus(await copySourceStatus(() => navigator.clipboard.writeText(url)));
  }
  return (
    <div className="project-result-actions">
      {importAction}
      <a className={importAction ? "project-chip" : "project-open"} href={url} target="_blank" rel="noreferrer">
        Open on site <span aria-hidden="true">↗</span>
      </a>
      <Button type="button" className="project-chip" onClick={() => void copy()}>
        Copy source link
      </Button>
      <ProjectLink className="project-chip" href={`${WORKSPACE}?new=link`} importContext={{ bookmark: { title, url } }}>
        Save a link only
      </ProjectLink>
      <p role="status">{copyStatus}</p>
    </div>
  );
}
