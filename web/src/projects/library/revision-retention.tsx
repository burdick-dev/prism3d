import { Banner, Button } from "../../ui";
import type { FileRevision } from "../data/file-api";
import { usePinRevision } from "../data/use-library";

const retention = { kept: "Kept", protected: "Protected", outside: "Outside policy" };

export function RetentionPreview({ revision }: { revision: FileRevision }) {
  const preview = revision.retention;
  if (!preview) return revision.pinned ? <strong>Pinned</strong> : null;
  return (
    <div className="project-chips">
      <span>Retention preview: {retention[preview]}</span>
      {revision.pinned && <strong>Pinned</strong>}
    </div>
  );
}

type Props = { id: string; revision: FileRevision; label: string };

export function RevisionPin({ id, revision, label }: Props) {
  const pin = usePinRevision(id, revision.id);
  if (typeof revision.pinned !== "boolean") return null;
  const action = revision.pinned ? "Unpin" : "Pin";
  return (
    <>
      <Button
        type="button"
        className="project-chip"
        aria-label={`${action} ${label}`}
        disabled={pin.isPending}
        onClick={() => pin.mutate(!revision.pinned)}
      >
        {action}
      </Button>
      {pin.isError && <Banner code="pin_unconfirmed">Could not confirm the pin change. Try again.</Banner>}
    </>
  );
}
