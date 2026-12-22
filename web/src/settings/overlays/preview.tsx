import { useState } from "react";
import type { OverlayOptions } from "../../overlays/options";
import { OverlayPreview } from "../../overlays/preview";
import { Button } from "../../ui";
import type { Printer } from "../../workshop/data/printers";
import { SettingsDialog } from "../settings-dialog";
import { outputSize } from "./controls";

type Props = { printer: Printer; options: OverlayOptions; create: () => void };

export function Preview({ printer, options, create }: Props) {
  const [playing, setPlaying] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const empty = !options.video && !options.fields.length;
  const frame = (
    <div className="overlay-frame" data-layout={options.layout}>
      <OverlayPreview printer={printer} options={options} playing={playing} />
    </div>
  );
  return (
    <section className="settings-card overlay-preview">
      <header className="settings-heading-row">
        <h2>Preview</h2>
        {options.video && (
          <Button type="button" className="link" onClick={() => setPlaying(!playing)}>
            {playing ? "Hide preview" : "Show preview"}
          </Button>
        )}
      </header>
      {expanded ? (
        <SettingsDialog
          className="overlay-output"
          heading="View output"
          busy={false}
          onCancel={() => setExpanded(false)}
        >
          {frame}
          <div className="actions">
            <Button type="button" onClick={() => setExpanded(false)}>
              Close
            </Button>
          </div>
        </SettingsDialog>
      ) : (
        frame
      )}
      <p className="quiet">{outputSize(options)}</p>
      <div className="overlay-choices">
        <Button type="button" variant="secondary" onClick={() => setExpanded(true)}>
          View output
        </Button>
        <Button type="button" disabled={empty} onClick={create}>
          Create OBS link
        </Button>
      </div>
      {empty && <p className="hint">Include camera video or select at least one shared detail.</p>}
    </section>
  );
}
