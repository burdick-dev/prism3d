import "./control-access.css";
import { bambuControls, type Printer } from "../data/printers";

export function ControlAccess({ printer, onEdit }: { printer: Printer; onEdit?: () => void }) {
  const access = bambuControls(printer);
  if (!access || access === "verified") return null;
  const manual = access === "manual";
  const title = manual ? "Controls enabled manually" : "Monitoring only";
  const detail = manual
    ? "Not verified by Prism3D"
    : printer.developer_mode === "off"
      ? "Developer Mode is off"
      : "Developer Mode not verified";
  const text = (
    <span>
      <strong>{title}</strong> · <span>{detail}</span>
    </span>
  );
  if (!onEdit) return <p className="control-access">{text}</p>;
  return (
    <button type="button" className="control-access" onClick={onEdit}>
      {text}
      <span className="control-access-chevron" aria-hidden="true">
        ›
      </span>
    </button>
  );
}

export function MonitoringDetail({ detail, onEdit }: { detail: string; onEdit?: () => void }) {
  return (
    <div className="monitoring-detail">
      <strong>Monitoring only</strong>
      <p>{detail} Readings keep updating.</p>
      {onEdit ? (
        <button type="button" className="link" onClick={onEdit}>
          Open Edit printer
        </button>
      ) : null}
    </div>
  );
}
