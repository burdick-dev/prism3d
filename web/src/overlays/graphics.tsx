import "./graphics.css";
import type { CSSProperties, ReactNode } from "react";
import { Mark } from "../brand/mark";
import { formatLeft } from "../workshop/data/printers";
import { fieldLabels, type OverlayOptions } from "./options";

export type OverlayData = {
  name?: string | undefined;
  model?: string | undefined;
  status?: string | undefined;
  file?: string | undefined;
  progress?: number | undefined;
  layer?: number | undefined;
  total_layers?: number | undefined;
  left?: number | undefined;
  nozzle?: number | undefined;
  bed?: number | undefined;
  chamber?: number | undefined;
};

type GraphicsProps = { options: OverlayOptions; data: OverlayData; children?: ReactNode };

/** Apply display choices to the preview and to the already restricted public response. */
function visibleData(data: OverlayData, fields: OverlayOptions["fields"]): OverlayData {
  const visible: OverlayData = {};
  for (const field of fields) {
    if (field === "layers") {
      visible.layer = data.layer;
      visible.total_layers = data.total_layers;
    } else if (field === "name" || field === "model" || field === "status" || field === "file") {
      visible[field] = data[field]?.trim();
    } else {
      visible[field] = data[field];
    }
  }
  return visible;
}

function Identity({ name, model, status }: OverlayData) {
  const printer = name || model;
  if (!printer && !status) return null;
  return (
    <div className="overlay-identity">
      {printer && (
        <div className="overlay-printer">
          {name && <span title={name}>{name}</span>}
          {model && <span title={model}>{model}</span>}
        </div>
      )}
      {status && (
        <span className="overlay-status" title={status}>
          {status}
        </span>
      )}
    </div>
  );
}

function ProgressBar({ progress }: { progress: number }) {
  return (
    <div
      className="overlay-progress"
      role="progressbar"
      aria-label="Job progress"
      aria-valuenow={progress}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <span style={{ width: `${progress}%` }} />
    </div>
  );
}

function layers({ layer, total_layers: total }: OverlayData) {
  if (layer == null) return null;
  return total == null ? `Layer ${layer}` : `Layer ${layer} of ${total}`;
}

function timeLeft(seconds: number) {
  return seconds === 0 ? "0 min left" : formatLeft(seconds).replace(/ m\b/, " min");
}

function Headline({ progress, left }: Pick<OverlayData, "progress" | "left">) {
  if (progress == null && left == null) return null;
  return (
    <div className="overlay-headline">
      {progress != null && <span className="overlay-percent">{Math.round(progress)}%</span>}
      {left != null && <span>{timeLeft(left)}</span>}
    </div>
  );
}

const heaters = ["nozzle", "bed", "chamber"] as const;

function temperatureReadings(data: OverlayData) {
  return heaters.flatMap((heater) => {
    const value = data[heater];
    if (value == null) return [];
    return <span key={heater}>{`${fieldLabels[heater]} ${Math.round(value)}°C`}</span>;
  });
}

function jobDetails(data: OverlayData) {
  const { progress, left, file } = data;
  const layer = layers(data);
  if (progress == null && left == null && !layer && !file) return null;
  return (
    <div className="overlay-job">
      <Headline progress={progress} left={left} />
      {layer && <span>{layer}</span>}
      {file && (
        <span className="overlay-file" title={file}>
          {file}
        </span>
      )}
    </div>
  );
}

function Readings({ data }: { data: OverlayData }) {
  const job = jobDetails(data);
  const temperatures = temperatureReadings(data);
  if (!job && !temperatures.length) return null;
  return (
    <div className="overlay-strip">
      {job}
      {temperatures.length > 0 && <div className="overlay-temperatures">{temperatures}</div>}
      {data.progress != null && <ProgressBar progress={data.progress} />}
    </div>
  );
}

export function OverlayGraphics({ options, data, children }: GraphicsProps) {
  const visible = visibleData(data, options.fields);
  const artwork = {
    "--overlay-from": options.from,
    "--overlay-to": options.to,
    "--overlay-opacity": `${options.opacity}%`,
  } as CSSProperties;
  return (
    <div className="overlay-graphics" data-layout={options.layout}>
      {options.video && children}
      <div className="overlay-art" data-style={options.style} data-size={options.size} style={artwork}>
        <div className="overlay-header">
          <Identity {...visible} />
          {options.logo && (
            <div className="overlay-logo">
              <Mark />
              Prism3D
            </div>
          )}
        </div>
        <Readings data={visible} />
      </div>
    </div>
  );
}
