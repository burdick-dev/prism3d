import { useEffect, useRef, useState } from "react";
import { fieldLabels, type OverlayOptions, overlayUrl } from "../../overlays/options";
import { Banner, Button, Field, Select } from "../../ui";
import type { Printer } from "../../workshop/data/printers";
import { SettingsDialog } from "../settings-dialog";
import { outputSize } from "./controls";
import { type LinkRequest, useCreateLink } from "./token-api";

type Lifetime = LinkRequest["lifetime_hours"];
const expires: Record<Lifetime, string> = { 1: "1 hour", 24: "24 hours", 720: "30 days", 8760: "1 year" };
export type IssuedLink = { id: string; url: string; description: string };

type CreateProps = {
  printer: Printer;
  options: OverlayOptions;
  close: () => void;
  created: (link: IssuedLink) => void;
};

function allowed(printer: Printer, label: string, details: string[], busy: boolean, changed: boolean) {
  return !busy && !changed && !!label.trim() && details.length > 0 && !!printer.overlay_revision;
}

function Refused({ changed }: { changed: boolean }) {
  if (changed) {
    return (
      <Banner code="printer_changed">
        The printer or camera changed. Cancel and check the preview before creating a new link.
      </Banner>
    );
  }
  return <Banner code="unconfirmed">Could not confirm creation. Check Overlay tokens before trying again.</Banner>;
}

export function CreateLink({ printer, options, close, created }: CreateProps) {
  const [label, setLabel] = useState("");
  const [hours, setHours] = useState<Lifetime>(24);
  const { video, fields } = options;
  const details = fields.map((field) => fieldLabels[field]);
  if (video) details.unshift("Camera video");
  const create = useCreateLink((id, token) => {
    created({
      id,
      url: overlayUrl(options, token),
      description: `${printer.name} · ${label.trim()} · Expires in ${expires[hours]} · ${details.join(" · ")}`,
    });
  });
  const busy = create.isPending;
  const changed = create.error?.message === "printer_changed";
  const disabled = !allowed(printer, label, details, busy, changed);
  return (
    <SettingsDialog className="overlay-create" heading="Create OBS link" busy={busy} onCancel={close}>
      <p>
        {printer.name} · {outputSize(options)}
      </p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (disabled || !printer.overlay_revision) return;
          create.mutate({
            printer_id: printer.id,
            revision: printer.overlay_revision,
            label: label.trim(),
            video,
            fields,
            lifetime_hours: hours,
          });
        }}
      >
        <Field
          label="Label"
          maxLength={60}
          value={label}
          disabled={busy}
          onChange={(event) => setLabel(event.target.value)}
        />
        <Select
          label="Expires after"
          value={hours}
          disabled={busy}
          onChange={(event) => setHours(Number(event.target.value) as Lifetime)}
        >
          {Object.entries(expires).map(([value, name]) => (
            <option key={value} value={value}>
              {name}
            </option>
          ))}
        </Select>
        <div>
          <strong>Anyone with the link can see</strong>
          <p>{details.length ? `${details.join(" · ")}. No controls or other printers.` : "Nothing selected."}</p>
        </div>
        {create.isError && <Refused changed={changed} />}
        <div className="overlay-choices">
          <Button type="button" variant="secondary" disabled={busy} onClick={close}>
            Cancel
          </Button>
          <Button type="submit" disabled={disabled}>
            {busy ? "Creating…" : "Create link"}
          </Button>
        </div>
      </form>
    </SettingsDialog>
  );
}

const copyNotices = {
  copied: "URL copied.",
  manual: "Could not copy automatically. Copy the selected URL instead.",
};

/** Copies the URL, or selects it for the person to copy when the browser will not: "copied" or "manual". */
export async function copyUrl(
  input: HTMLInputElement,
  clipboard: Pick<Clipboard, "writeText"> | undefined,
): Promise<keyof typeof copyNotices> {
  try {
    if (clipboard) {
      await clipboard.writeText(input.value);
      return "copied";
    }
  } catch {
    // The browser may deny clipboard access even when the API is present.
  }
  input.focus();
  input.select();
  return "manual";
}

export function BrowserSource({ link, close }: { link: IssuedLink; close: () => void }) {
  const title = useRef<HTMLHeadingElement>(null);
  const url = useRef<HTMLInputElement>(null);
  const [notice, setNotice] = useState("");
  useEffect(() => title.current?.focus(), []);
  async function copy() {
    if (url.current) setNotice(copyNotices[await copyUrl(url.current, navigator.clipboard)]);
  }
  return (
    <section className="settings-card overlay-link">
      <h2 ref={title} tabIndex={-1}>
        Browser source
      </h2>
      <p className="quiet">Copy this URL into OBS now. It’s shown only once. Anyone with this link can view it.</p>
      <p>{link.description}</p>
      <input
        ref={url}
        aria-label="OBS URL"
        readOnly
        autoComplete="off"
        value={link.url}
        onFocus={(event) => event.target.select()}
      />
      <div className="actions">
        <Button type="button" onClick={() => void copy()}>
          Copy URL
        </Button>
        <a href={link.url} rel="noopener noreferrer" target="_blank">
          Open overlay
        </a>
        <Button type="button" className="link" onClick={close}>
          Done
        </Button>
      </div>
      {notice && <p role="status">{notice}</p>}
    </section>
  );
}
