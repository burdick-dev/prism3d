import "./control-access.css";
import { bambuControlCopy } from "../data/bambu-control-copy";
import { bambuControls, type Printer } from "../data/printers";

export function ControlAccess({ printer, onEdit }: { printer: Printer; onEdit?: (() => void) | undefined }) {
  const message = accessMessage(printer);
  if (!message) return null;
  const text = (
    <span>
      <strong>{message.title}</strong> · <span>{message.detail}</span>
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

function accessMessage(printer: Printer) {
  switch (bambuControls(printer)) {
    case "manual":
      return bambuControlCopy.manual;
    case "monitoring_only":
      return printer.developer_mode === "off" ? bambuControlCopy.off : bambuControlCopy.unverified;
  }
  return undefined;
}

export function MonitoringDetail({ detail, onEdit }: { detail: string; onEdit?: (() => void) | undefined }) {
  return (
    <div className="monitoring-detail">
      <strong>{bambuControlCopy.monitoringOnly}</strong>
      <p>{detail} Readings keep updating.</p>
      {onEdit ? (
        <button type="button" className="link" onClick={onEdit}>
          Open Edit printer
        </button>
      ) : null}
    </div>
  );
}
