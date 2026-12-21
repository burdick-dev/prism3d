import { nozzleSize } from "../data/details";
import type { Printer } from "../data/printers";
import { ConnectionPill } from "./connection-pill";
import { CardSection } from "./section";
import "./snapmaker-u1.css";

/** A missing temperature or extruder must not move another head into its place. */
function nozzleSizes(printer: Printer) {
  const sizes = ["T1", "T2", "T3", "T4"].map((label) => {
    const diameter = printer.toolheads?.find((head) => head.label === label)?.nozzle?.diameter;
    const size = diameter != null && diameter > 0 ? `${nozzleSize(diameter)} mm` : null;
    return { label, size };
  });
  return sizes.some((head) => head.size) ? sizes : [];
}

export function U1Connection({ printer, expanded }: { printer: Printer; expanded: boolean }) {
  if (!expanded || printer.model.id !== "snapmaker-u1" || printer.status !== "connected") return null;
  const firmware = printer.details?.firmware_version;
  return (
    <div className="u1-connection">
      <ConnectionPill title="Connection" label="Moonraker · on your network">
        <ConnectionDetails printer={printer} />
      </ConnectionPill>
      {firmware && <span className="connection-pill">Firmware {firmware}</span>}
    </div>
  );
}

function ConnectionDetails({ printer }: { printer: Printer }) {
  const firmware = printer.details?.firmware_version;
  const mode = printer.details?.configured_mode;
  const sizes = nozzleSizes(printer).filter((head) => head.size);
  return (
    <>
      <dl className="connection-details">
        <dt>Moonraker on your network</dt>
        <dd>Connected</dd>
        {firmware && (
          <>
            <dt>Firmware</dt>
            <dd>{firmware}</dd>
          </>
        )}
        {sizes.length > 0 && (
          <>
            <dt>Nozzles</dt>
            <dd>{sizes.map(({ label, size }) => `${label} ${size}`).join(" · ")}</dd>
          </>
        )}
        {mode && (
          <>
            <dt>Mode set on the printer</dt>
            <dd>{mode === "cloud" ? "Cloud mode" : "LAN mode"}</dd>
          </>
        )}
      </dl>
      <p className="job-detail">
        {mode &&
          "The mode is a setting read from the printer. It does not show whether the printer is connected to Snapmaker Cloud. "}
        Prism3D reads and controls this printer over your network only.
      </p>
    </>
  );
}

export function U1Nozzles({ printer }: { printer: Printer }) {
  if (printer.model.id !== "snapmaker-u1") return null;
  const sizes = nozzleSizes(printer);
  if (!sizes.length) return null;
  return (
    <CardSection title="Nozzles">
      <ul className="u1-nozzles" aria-label="Nozzle diameters">
        {sizes.map(({ label, size }) => (
          <li key={label}>
            <span>{label}</span>
            {size ? <strong>{size}</strong> : <span>not reported</span>}
          </li>
        ))}
      </ul>
    </CardSection>
  );
}
