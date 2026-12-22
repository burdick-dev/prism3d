import { useState } from "react";
import { ConfirmDialog } from "../confirm-dialog";
import { SettingsDialog } from "../settings/settings-dialog";
import { Banner, Button } from "../ui";
import { type Clip, type Render, recorded, useChange } from "./data";

export function IncompleteWarning() {
  return <Banner>Incomplete timelapse. Recording stopped at the capture limit.</Banner>;
}

export function Review({ clip, close }: { clip: Clip; close: () => void }) {
  const [choice, setChoice] = useState("");
  const attach = useChange();
  const selected = clip.choices.some(({ id }) => id === choice);
  const single = clip.choices.length === 1;
  return (
    <SettingsDialog
      className="tl-review"
      heading={single ? "Review recording" : "Review recordings"}
      busy={attach.isPending}
      onCancel={close}
    >
      <strong>{single ? "Check that this file matches the print" : "Choose the matching file"}</strong>
      <p>
        {clip.printer_name} · {clip.name} · {recorded(clip)}
      </p>
      {clip.choices.map(({ id, name }) => (
        <label key={id}>
          <input
            type="radio"
            name="recording"
            checked={id === choice}
            disabled={attach.isPending}
            onChange={() => setChoice(id)}
          />
          {name}
        </label>
      ))}
      <p>No automatic match. Select a file to attach it.</p>
      {attach.isError && <Banner>Could not attach the recording. Check the file and try again.</Banner>}
      <div className="actions">
        <Button variant="secondary" disabled={attach.isPending} onClick={close}>
          Leave unlinked
        </Button>
        <Button
          disabled={!selected || attach.isPending}
          onClick={() => attach.mutate({ type: "attach", clip, choice_id: choice }, { onSuccess: close })}
        >
          Attach to print
        </Button>
      </div>
    </SettingsDialog>
  );
}

export function DeleteClip({ clip }: { clip: Clip }) {
  const [asking, setAsking] = useState(false);
  const remove = useChange();
  return (
    <>
      <Button className="link danger" onClick={() => setAsking(true)}>
        Delete timelapse
      </Button>
      {asking && (
        <ConfirmDialog
          title="Delete timelapse?"
          confirm="Delete"
          busyConfirm="Deleting…"
          busy={remove.isPending}
          notice={remove.isError ? "Could not delete this timelapse. Try again." : null}
          onCancel={() => {
            if (remove.isPending) return;
            remove.reset();
            setAsking(false);
          }}
          onConfirm={() => remove.mutate({ type: "delete", clip }, { onSuccess: () => setAsking(false) })}
        >
          Permanently delete “{clip.name}” from Prism3D? This cannot be undone.
        </ConfirmDialog>
      )}
    </>
  );
}

export function Progress({ clip, render, close }: { clip: Clip; render: Render; close?: () => void }) {
  const cancel = useChange();
  return (
    <div className="tl-progress">
      <strong>
        {render.state === "queued" ? "Queued" : "Rendering in the background"} · {render.progress}%
      </strong>
      <progress aria-label={`Rendering ${clip.name}`} value={render.progress} max={100} />
      <p>Canceling keeps the original.</p>
      {cancel.isError && <Banner>Could not cancel the render. Check its progress and try again.</Banner>}
      <div className="actions">
        <Button
          variant="secondary"
          disabled={cancel.isPending}
          onClick={() =>
            cancel.mutate({ type: "cancel", clip, render_id: render.id }, close ? { onSuccess: close } : {})
          }
        >
          Cancel render
        </Button>
        {close && (
          <Button onClick={close} disabled={cancel.isPending}>
            Gallery
          </Button>
        )}
      </div>
    </div>
  );
}
