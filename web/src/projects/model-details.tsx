import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { Button } from "../ui";
import { listingTitle, type SearchResult } from "./data/api";
import "../confirm-dialog.css";
import "./model-details.css";

type ModelProps = {
  result: SearchResult;
  community: string;
  provider: string;
  dismiss: () => void;
  children: ReactNode;
};

export function ModelDetails({ result, community, provider, dismiss, children }: ModelProps) {
  const title = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current;
    node?.showModal();
    return () => node?.close();
  }, []);
  const description = result.details || result.snippet;
  return (
    <dialog
      ref={dialog}
      className="dialog model-details"
      aria-labelledby={title}
      onClose={({ currentTarget }) => {
        if (!currentTarget.open && currentTarget.isConnected) dismiss();
      }}
    >
      <div className="dialog-body">
        <header>
          <h2 id={title}>Model details</h2>
          <Button type="button" variant="secondary" onClick={() => dialog.current?.close()}>
            Close
          </Button>
        </header>
        <Pictures result={result} />
        <p className="project-label">{result.domain}</p>
        <h3 className="library-subtitle">{listingTitle(result)}</h3>
        {description && <p className="model-excerpt">{description}</p>}
        {children}
        <footer>
          Preview from {provider} · Open on {community} for the full listing
        </footer>
      </div>
    </dialog>
  );
}

function Pictures({ result }: { result: SearchResult }) {
  const [pictures, setPictures] = useState(result.images ?? []);
  const [index, setIndex] = useState(0);
  const src = pictures[index];
  if (!src) return null;

  function discard() {
    const remaining = pictures.filter((url) => url !== src);
    setPictures(remaining);
    setIndex(Math.max(0, Math.min(index, remaining.length - 1)));
  }

  return (
    <div className="model-pictures">
      <img key={src} src={src} alt={result.title} referrerPolicy="no-referrer" onError={discard} />
      {pictures.length > 1 && (
        <div className="model-navigation">
          <Button type="button" disabled={index === 0} onClick={() => setIndex(index - 1)}>
            <span aria-hidden="true">‹ </span>Previous
          </Button>
          <span className="model-dots" aria-hidden="true">
            {pictures.map((url) => (
              <span key={url} data-active={url === src} />
            ))}
          </span>
          <span role="status">
            {index + 1} of {pictures.length}
          </span>
          <Button type="button" disabled={index === pictures.length - 1} onClick={() => setIndex(index + 1)}>
            Next<span aria-hidden="true"> ›</span>
          </Button>
        </div>
      )}
    </div>
  );
}
