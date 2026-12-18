import { Banner, Button } from "../../ui";
import type { FileRevision } from "../data/file-api";
import { usePinRevision } from "../data/use-library";

const retention = { kept: "Kept", protected: "Protected", outside: "Outside policy" };

export function RetentionPreview({ revision }: { revision: FileRevision }) {
  if (!revision.retention && !revision.pinned) return null;
  return (
    <div className="project-chips">
      {revision.retention && <span>Retention preview: {retention[revision.retention]}</span>}
      {revision.pinned && <strong>Pinned</strong>}
    </div>
  );
}

type Props = { id: string; revision: FileRevision; label: string };

export function RevisionPin({ id, revision, label }: Props) {
  const pin = usePinRevision(id, revision.id);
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
      {pin.isError && <Banner>Could not confirm the pin change. Try again.</Banner>}
    </>
  );
}
