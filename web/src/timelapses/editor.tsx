import { useRef, useState } from "react";
import { ConfirmDialog } from "../confirm-dialog";
import { Banner, Button, PageHeader, Select } from "../ui";
import { type Clip, Conflict, rendering, seconds, useChange } from "./data";
import { Player, Speed, type Trim } from "./viewer";

type SaveAs = "copy" | "replace";
type Props = { clip: Clip; submitted: (view: SaveAs) => void; onConflict: () => void };

export function Editor(props: Props) {
  const { clip } = props;
  const [mediaDuration, setMediaDuration] = useState(0);
  // The server validates the exact endpoint; the browser's metadata can round up.
  const duration = clip.duration ?? mediaDuration;
  const [start, setStart] = useState(0);
  const [end, setEnd] = useState<number>();
  const stop = end ?? duration;
  const trim = start < stop && stop <= duration ? { start, end: stop } : undefined;
  return (
    <>
      <PageHeader title="Edit timelapse" />
      <div className="tl-columns">
        <Player clip={clip} trim={trim} onDuration={setMediaDuration}>
          <Slider label="Start" max={duration} value={start} change={setStart} />
          <Slider label="End" max={duration} value={stop} change={setEnd} />
          {!duration && <p>Waiting for video duration…</p>}
          {!!duration && !trim && <Banner>Choose an end after the start and within the video.</Banner>}
        </Player>
        <Output {...props} trim={trim} />
      </div>
    </>
  );
}

type SliderProps = { label: string; max: number; value: number; change: (value: number) => void };

function Slider({ label, value, max, change }: SliderProps) {
  const volume = label === "Volume";
  const text = volume ? `${value}%` : seconds(value);
  return (
    <label className="tl-slider">
      {label} <strong>{text}</strong>
      <input
        aria-label={label}
        aria-valuetext={text}
        type="range"
        step={volume ? 1 : 0.001}
        min="0"
        max={max}
        disabled={!max}
        value={value}
        onChange={({ target }) => change(Number(target.value))}
      />
    </label>
  );
}

function Music({ file, change }: { file?: File | undefined; change: (file?: File) => void }) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <div className="tl-music">
      <label>
        Music track
        <input ref={input} type="file" accept=".mp3,.wav" onChange={({ target }) => change(target.files?.[0])} />
      </label>
      {file && (
        <Button
          className="link"
          onClick={() => {
            if (input.current) input.current.value = "";
            change();
          }}
        >
          Remove music
        </Button>
      )}
    </div>
  );
}

function invalidTrack(file?: File) {
  return !!file && (!/\.(mp3|wav)$/i.test(file.name) || !file.size || file.size > 16 * 1024 * 1024);
}

function renderBody(trim: Trim, speed: number, volume: number, replace: boolean, music?: File) {
  const body = new FormData();
  for (const [name, value] of Object.entries({ ...trim, speed, volume, replace })) body.set(name, String(value));
  if (music) body.set("music", music);
  return body;
}

function RenderAction({
  disabled,
  replace,
  submit,
  render,
  name,
}: {
  disabled: boolean;
  replace: boolean;
  submit: () => void;
  render: ReturnType<typeof useChange>;
  name: string;
}) {
  const [confirm, setConfirm] = useState(false);
  const notice = render.isError ? "Could not start the render. Check your settings and try again." : null;
  function cancel() {
    if (render.isPending) return;
    render.reset();
    setConfirm(false);
  }
  return (
    <>
      {!confirm && notice && <Banner>{notice}</Banner>}
      <Button disabled={disabled} onClick={replace ? () => setConfirm(true) : submit}>
        {replace ? "Replace original" : "Render copy"}
      </Button>
      {confirm && (
        <ConfirmDialog
          title="Replace original?"
          confirm="Replace"
          busyConfirm="Starting…"
          busy={render.isPending}
          notice={notice}
          onConfirm={submit}
          onCancel={cancel}
        >
          “{name}” will be replaced when the render succeeds. This cannot be undone.
        </ConfirmDialog>
      )}
    </>
  );
}

function Output({ clip, trim, submitted, onConflict }: Props & { trim?: Trim | undefined }) {
  const [speed, setSpeed] = useState(1);
  const [volume, setVolume] = useState(100);
  const [music, setMusic] = useState<File>();
  const [saveAs, setSaveAs] = useState<SaveAs>("copy");
  const render = useChange();
  const replace = saveAs === "replace";
  const invalid = invalidTrack(music);
  const blocked = invalid || render.isPending || rendering(clip);

  function submit() {
    if (!trim || blocked) return;
    const body = renderBody(trim, speed, volume, replace, music);
    render.mutate(
      { type: "render", clip, body },
      {
        onSuccess: () => submitted(saveAs),
        onError: (error) => {
          if (error instanceof Conflict) onConflict();
        },
      },
    );
  }

  return (
    <section className="card tl-output">
      <h2>Output</h2>
      <Speed label="Video speed" value={speed} change={setSpeed} />
      <Music file={music} change={setMusic} />
      {invalid ? (
        <Banner>Choose a nonempty MP3 or WAV up to 16 MiB.</Banner>
      ) : (
        <p>Optional · MP3 or WAV up to 16 MiB</p>
      )}
      <Slider label="Volume" value={volume} max={100} change={setVolume} />
      <Select label="Save as" value={saveAs} onChange={({ target }) => setSaveAs(target.value as SaveAs)}>
        <option value="copy">New copy</option>
        <option value="replace">Replace original</option>
      </Select>
      {trim && (
        <p>
          {seconds((trim.end - trim.start) / speed)} · MP4 ·{" "}
          {replace ? "Original kept until the render succeeds." : "Original stays available."}
        </p>
      )}
      <RenderAction disabled={!trim || blocked} replace={replace} submit={submit} render={render} name={clip.name} />
    </section>
  );
}
