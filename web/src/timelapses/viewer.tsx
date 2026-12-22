import { type ReactNode, useState } from "react";
import { Banner, Button, PageHeader, Select } from "../ui";
import { DeleteClip, IncompleteWarning } from "./actions";
import { type Clip, recorded, refreshLibrary, rendering, seconds, source, useVideo, videoUrl } from "./data";
import "./player.css";

export function Speed({ label, value, change }: { label: string; value: number; change: (rate: number) => void }) {
  const rates = [0.5, 1, 1.5, 2, 4];
  // Native video controls can select additional rates.
  if (!rates.includes(value)) rates.push(value);
  return (
    <Select label={label} value={value} onChange={(event) => change(Number(event.target.value))}>
      {rates.map((rate) => (
        <option value={rate} key={rate}>
          {rate}×
        </option>
      ))}
    </Select>
  );
}

export type Trim = { start: number; end: number };

type PlayerProps = {
  clip: Clip;
  trim?: Trim | undefined;
  onDuration?: (seconds: number) => void;
  children?: ReactNode;
};

function applyTrim(video: HTMLVideoElement, trim?: Trim) {
  if (trim && (video.currentTime < trim.start || video.currentTime >= trim.end)) video.currentTime = trim.start;
}

export function Player({ clip, trim, onDuration, children }: PlayerProps) {
  const player = useVideo(videoUrl(clip));
  const [speed, setSpeed] = useState(1);
  const [error, setError] = useState(false);
  return (
    <div className="card tl-player">
      <video
        ref={player}
        aria-label={clip.name}
        controls
        muted
        playsInline
        preload="metadata"
        onLoadedMetadata={({ currentTarget }) => {
          setError(false);
          if (Number.isFinite(currentTarget.duration)) onDuration?.(currentTarget.duration);
        }}
        onError={() => {
          setError(true);
          // Native playback does not expose a 409 from a stale media request.
          void refreshLibrary();
        }}
        onRateChange={({ currentTarget }) => setSpeed(currentTarget.playbackRate)}
        onPlay={({ currentTarget }) => applyTrim(currentTarget, trim)}
        onTimeUpdate={({ currentTarget: video }) => {
          if (trim && !video.paused && video.currentTime >= trim.end) video.pause();
        }}
      />
      {error && <Banner>Could not play this video. Try downloading the MP4.</Banner>}
      <Speed
        label="Playback speed"
        value={speed}
        change={(rate) => {
          setSpeed(rate);
          if (player.current) player.current.playbackRate = rate;
        }}
      />
      {children}
    </div>
  );
}

export function Viewer({ clip, edit }: { clip: Clip; edit: () => void }) {
  return (
    <>
      <PageHeader title={clip.name} />
      <div className="tl-columns">
        <Player clip={clip} />
        <section className="card tl-details">
          <h2>Print details</h2>
          {clip.incomplete && <IncompleteWarning />}
          <dl>
            <dt>Printer</dt>
            <dd>{clip.printer_name}</dd>
            <dt>Source</dt>
            <dd>{source[clip.kind]}</dd>
            <dt>Recorded</dt>
            <dd>{recorded(clip)}</dd>
            <dt>Print layers</dt>
            <dd>{clip.layers ?? "Unknown"}</dd>
            <dt>Duration</dt>
            <dd>{clip.duration === null ? "Unknown" : seconds(clip.duration)}</dd>
          </dl>
          <div className="actions">
            <a className="tl-link" href={`${videoUrl(clip)}&download=true`} download>
              Download MP4
            </a>
            <Button disabled={rendering(clip)} onClick={edit}>
              Edit timelapse
            </Button>
          </div>
          {!rendering(clip) && <DeleteClip clip={clip} />}
        </section>
      </div>
    </>
  );
}
