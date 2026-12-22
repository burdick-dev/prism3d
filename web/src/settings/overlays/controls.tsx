import { defaultOverlay, fieldLabels, type OverlayField, type OverlayOptions } from "../../overlays/options";
import { Button, Select } from "../../ui";
import { cameraFrameRates } from "../../workshop/data/camera-preferences";
import type { Printer } from "../../workshop/data/printers";

type Controls = {
  options: OverlayOptions;
  change: (patch: Partial<OverlayOptions>) => void;
};

type SourceProps = Controls & {
  printer: Printer;
  printers: Printer[];
  select: (id: string) => void;
  hasCamera: boolean;
};

export function frameRate(fps: number) {
  return fps === 0 ? "Original" : `${fps} fps`;
}

export function outputSize({ layout, fps }: OverlayOptions) {
  const dimensions = layout === "portrait" ? "1080 × 1920" : "1920 × 1080";
  return `${dimensions} · ${frameRate(fps)}`;
}

export function Source({ printer, printers, select, hasCamera, options, change }: SourceProps) {
  return (
    <section className="settings-card overlay-controls">
      <h2>Source</h2>
      <select aria-label="Printer" value={printer.id} onChange={(event) => select(event.target.value)}>
        {printers.map(({ id, name, model }) => (
          <option key={id} value={id}>
            {name} · {model.name}
          </option>
        ))}
      </select>
      <div className="overlay-choices">
        {(["landscape", "portrait"] as const).map((layout) => (
          <Button
            key={layout}
            type="button"
            aria-pressed={layout === options.layout}
            onClick={() => change({ layout })}
          >
            {layout === "landscape" ? "Landscape" : "Portrait"}
          </Button>
        ))}
      </div>
      <div className="overlay-choices">
        <Select
          label="Frame rate"
          value={options.fps}
          onChange={(event) => change({ fps: Number(event.target.value) })}
        >
          {cameraFrameRates.map((fps) => (
            <option key={fps} value={fps}>
              {frameRate(fps)}
            </option>
          ))}
        </Select>
        <Select
          label="Text size"
          value={options.size}
          onChange={(event) => change({ size: event.target.value as OverlayOptions["size"] })}
        >
          <option value="small">Small</option>
          <option value="medium">Medium</option>
          <option value="large">Large</option>
        </Select>
      </div>
      <label className="overlay-check">
        <input
          type="checkbox"
          checked={options.video}
          disabled={!hasCamera}
          onChange={(event) => change({ video: event.target.checked })}
        />
        Include camera video
      </label>
      {!hasCamera && <p className="hint">This printer has no supported shared camera.</p>}
      {options.video && options.fps > 0 && ["rtsp", "webrtc"].includes(printer.camera?.kind ?? "") && (
        <p className="hint">A limit shows only key frames. For smoother video, choose Original.</p>
      )}
    </section>
  );
}

export function SharedDetails({ options: { fields }, change }: Controls) {
  function toggle(field: OverlayField, checked: boolean) {
    change({ fields: checked ? [...fields, field] : fields.filter((item) => item !== field) });
  }
  return (
    <section className="settings-card overlay-controls">
      <header className="settings-heading-row">
        <h2>Shared details</h2>
        <Button type="button" className="link" onClick={() => change({ fields: defaultOverlay.fields })}>
          Reset
        </Button>
      </header>
      <div className="overlay-fields">
        {(Object.keys(fieldLabels) as OverlayField[]).map((field) => (
          <label key={field} className="overlay-check">
            <input
              type="checkbox"
              checked={fields.includes(field)}
              onChange={(event) => toggle(field, event.target.checked)}
            />
            {fieldLabels[field]}
          </label>
        ))}
      </div>
      <p className="hint">File names are off by default.</p>
    </section>
  );
}

const styles = { classic: "Classic", ribbon: "Ribbon", minimal: "Minimal" };

export function Appearance({ options, change }: Controls) {
  return (
    <section className="settings-card overlay-controls">
      <h2>Appearance</h2>
      <div className="overlay-choices">
        {(Object.keys(styles) as OverlayOptions["style"][]).map((style) => (
          <Button key={style} type="button" aria-pressed={style === options.style} onClick={() => change({ style })}>
            {styles[style]}
          </Button>
        ))}
      </div>
      <div className="overlay-backdrop">
        <label>
          Backdrop opacity <span aria-hidden="true">{options.opacity}%</span>
          <input
            type="range"
            min={0}
            max={100}
            value={options.opacity}
            aria-valuetext={`${options.opacity}%`}
            onChange={(event) => change({ opacity: Number(event.target.value) })}
          />
        </label>
        <input
          type="color"
          aria-label="Gradient start"
          value={options.from}
          onChange={(event) => change({ from: event.target.value })}
        />
        <input
          type="color"
          aria-label="Gradient end"
          value={options.to}
          onChange={(event) => change({ to: event.target.value })}
        />
      </div>
      <label className="overlay-check">
        <input type="checkbox" checked={options.logo} onChange={(event) => change({ logo: event.target.checked })} />
        Show Prism3D logo
      </label>
    </section>
  );
}
