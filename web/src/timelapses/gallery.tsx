import { useEffect, useRef, useState } from "react";
import { Banner, Button } from "../ui";
import { DeleteClip, IncompleteWarning, Progress, Review } from "./actions";
import { type Clip, type Printer, rendering, seconds, source, useChange, useVideo, videoUrl } from "./data";

type Open = (clip: Clip, view: "watch" | "edit") => void;

export function Gallery({
  clips,
  printers,
  filter,
  setFilter,
  open,
}: {
  clips: Clip[];
  printers: Printer[];
  filter: string;
  setFilter: (id: string) => void;
  open: Open;
}) {
  const names = new Map(printers.map(({ id, name }) => [id, name]));
  for (const clip of clips) {
    if (!names.has(clip.printer_id)) names.set(clip.printer_id, clip.printer_name);
  }
  const active = names.has(filter) ? filter : "";
  const chips: [string, string][] = [["", "All printers"], ...names];
  const shown = clips.filter((clip) => !active || clip.printer_id === active);
  return (
    <>
      <fieldset className="chips" aria-label="Filter by printer">
        {chips.map(([id, name]) => (
          <Button
            key={id}
            className={active === id ? "chip current" : "chip"}
            aria-pressed={active === id}
            onClick={() => setFilter(id)}
          >
            {name}
          </Button>
        ))}
      </fieldset>
      {!shown.length && (
        <div className="empty">
          <h2>No timelapses yet</h2>
          <p>Choose how to record future prints in Capture settings.</p>
        </div>
      )}
      <div className="tl-grid">
        {shown.map((clip) =>
          clip.state === "ready" ? (
            <Recording key={clip.id} clip={clip} open={open} />
          ) : (
            <Pending key={clip.id} clip={clip} />
          ),
        )}
      </div>
    </>
  );
}

function Thumbnail({ clip, watch }: { clip: Clip; watch: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  const [visible, setVisible] = useState(false);
  const preview = useVideo(visible ? `${videoUrl(clip)}#t=0.001` : undefined);
  useEffect(() => {
    if (!button.current || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) setVisible(entry.isIntersecting);
    });
    observer.observe(button.current);
    return () => observer.disconnect();
  }, []);
  return (
    <Button ref={button} className="tl-thumbnail" aria-label={`Watch ${clip.name}`} onClick={watch}>
      {visible && <video ref={preview} muted playsInline preload="metadata" />}
      <span aria-hidden="true">▶</span>
    </Button>
  );
}

function failure(error: string | null) {
  // Older imports can carry a protocol code rather than a message.
  return error?.includes(" ") ? error : null;
}

function recordingDetails(clip: Clip) {
  const details = [clip.printer_name];
  if (clip.layers !== null) details.push(`${clip.layers} layers`);
  if (clip.duration !== null) details.push(seconds(clip.duration));
  return details.join(" · ");
}

function Recording({ clip, open }: { clip: Clip; open: Open }) {
  const watch = () => open(clip, "watch");
  return (
    <article className="card tl-recording" aria-label={clip.name}>
      <Thumbnail clip={clip} watch={watch} />
      <div className="tl-row">
        <h2>{clip.name}</h2>
        <strong className="tl-source">{source[clip.kind]}</strong>
      </div>
      <p>{recordingDetails(clip)}</p>
      {clip.incomplete && <IncompleteWarning />}
      {clip.render?.state === "failed" && (
        <p className="tl-error">Render failed. {failure(clip.render.error)} Edit to try again.</p>
      )}
      <div className="tl-row">
        <Button variant="secondary" onClick={watch}>
          View print
        </Button>
        {!rendering(clip) && (
          <Button variant="secondary" onClick={() => open(clip, "edit")}>
            Edit
          </Button>
        )}
      </div>
      {clip.render && rendering(clip) && <Progress clip={clip} render={clip.render} />}
    </article>
  );
}

function noFrames(clip: Clip) {
  return clip.kind === "layers" && !clip.layers;
}

function CaptureStatus({ clip }: { clip: Clip }) {
  switch (clip.state) {
    case "review":
      return <p>Check the recording before attaching it to this print.</p>;
    case "capturing":
      return <p>Capturing{clip.layers !== null && ` · ${clip.layers} layers`}</p>;
    case "processing":
      return <p>Processing</p>;
    default:
      if (noFrames(clip)) return <p className="tl-error">No frames recorded. Check layer reporting and the camera.</p>;
      return (
        <p className="tl-error">
          Recording failed. {failure(clip.error) ?? "Check the printer and recording settings."}
        </p>
      );
  }
}

function Pending({ clip }: { clip: Clip }) {
  const [reviewing, setReviewing] = useState(false);
  const retry = useChange();
  return (
    <article className="card tl-row tl-pending" aria-label={clip.name}>
      <div>
        <h2>{clip.state === "review" ? "Recording not linked" : clip.name}</h2>
        <p>
          {clip.printer_name} · {clip.state === "review" ? clip.name : source[clip.kind]}
        </p>
        <CaptureStatus clip={clip} />
        {retry.isError && <Banner>Could not retry this recording. Try again.</Banner>}
      </div>
      {clip.state === "review" && (
        <div className="actions">
          <DeleteClip clip={clip} />
          <Button variant="secondary" onClick={() => setReviewing(true)}>
            Review files
          </Button>
          {reviewing && <Review clip={clip} close={() => setReviewing(false)} />}
        </div>
      )}
      {clip.state === "failed" && (
        <div className="actions">
          <DeleteClip clip={clip} />
          <Button disabled={retry.isPending || noFrames(clip)} onClick={() => retry.mutate({ type: "retry", clip })}>
            Retry
          </Button>
        </div>
      )}
    </article>
  );
}
