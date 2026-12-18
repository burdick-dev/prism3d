import { type ReactNode, useId, useRef, useState } from "react";
import { Banner, Button, Select } from "../../ui";
import type { InboxFile, InboxSource } from "../data/library-api";
import { projectSize } from "../data/project-presentation";
import { useInbox, useLibrary } from "../data/use-library";
import "./inbox-picker.css";

type PickerProps = {
  action: "Import" | "Select";
  onSelect: (source: InboxSource) => void;
  disabled?: boolean;
};

export function InboxPicker({
  initialInbox,
  onSelect,
  children,
  ...props
}: PickerProps & { initialInbox?: string; children?: ReactNode }) {
  // Both import views already loaded the Library. Opening a dialog must not reread it.
  const { data } = useLibrary({ enabled: false });
  const [open, setOpen] = useState(false);
  const [name, setName] = useState(initialInbox);
  const trigger = useRef<HTMLButtonElement>(null);
  const names = data?.inboxes;
  if (!names?.length) return children;
  const inbox = name && names.includes(name) ? name : names[0];

  function select(source: InboxSource) {
    setOpen(false);
    trigger.current?.focus();
    onSelect(source);
  }

  return (
    <>
      {!open && children}
      <div className="inbox-picker">
        <button
          type="button"
          className="secondary"
          ref={trigger}
          aria-expanded={open}
          disabled={props.disabled}
          onClick={() => setOpen(!open)}
        >
          {open ? (children ? "Use a local file" : "Close Inbox") : "Choose from Inbox"}
        </button>
        {open ? (
          <>
            <p>Projects copies the 3MF into your Library and leaves the original untouched.</p>
            <div className="project-destination">
              {names.length === 1 ? (
                <>
                  Inbox folder <strong>{inbox}</strong>
                </>
              ) : (
                <Select label="Inbox folder" value={inbox} onChange={(event) => setName(event.currentTarget.value)}>
                  {names.map((folder) => (
                    <option key={folder} value={folder}>
                      {folder}
                    </option>
                  ))}
                </Select>
              )}
            </div>
            <InboxFiles inbox={inbox} {...props} onSelect={select} />
          </>
        ) : null}
      </div>
    </>
  );
}

function InboxFiles({ inbox, ...props }: PickerProps & { inbox: string }) {
  const query = useInbox(inbox);
  return (
    <>
      <Button type="button" variant="secondary" disabled={query.isFetching} onClick={() => void query.refetch()}>
        Refresh Inbox
      </Button>
      <InboxResults query={query} inbox={inbox} {...props} />
    </>
  );
}

function InboxResults({ query, inbox, ...props }: PickerProps & { query: ReturnType<typeof useInbox>; inbox: string }) {
  if (query.isPending || query.isFetching) return <p role="status">Loading Inbox…</p>;
  if (query.isError) return <Banner>This Inbox is unavailable. Refresh or choose a local file.</Banner>;
  const { files, truncated } = query.data;
  if (!truncated && !files.length) return <p role="status">No 3MF files in this Inbox.</p>;
  return (
    <>
      {truncated ? <p role="status">Partial list. Move older files out of this Inbox and refresh.</p> : null}
      {files.length > 0 ? (
        <ul className="inbox-files">
          {files.map((file) => (
            <InboxRow key={file.name} inbox={inbox} file={file} {...props} />
          ))}
        </ul>
      ) : null}
    </>
  );
}

const modified = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

function InboxRow({ inbox, file, action, onSelect, disabled }: PickerProps & { inbox: string; file: InboxFile }) {
  const detail = useId();
  return (
    <li>
      <Button
        type="button"
        disabled={disabled}
        aria-label={`${action} ${file.name}`}
        aria-describedby={detail}
        onClick={() => onSelect({ kind: "inbox", inbox, file })}
      >
        <span>
          <strong>{file.name}</strong>
          <span id={detail}>
            {projectSize(file.size)} · {modified.format(file.modified_at * 1000)}
          </span>
        </span>
        {action}
      </Button>
    </li>
  );
}
