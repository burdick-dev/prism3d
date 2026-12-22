import { useState } from "react";
import { Banner } from "../../ui";
import { useDryer } from "../data/automatic-drying";
import { SpoolDialog } from "../spool-page/dialog";
import { ReviewSession } from "./review-session";

export type HistoryEntry = { place: { code: string; name: string }; id: string };
type Props = { entry: HistoryEntry; close: () => void };

/** A spool visit is only part of a session. Read the whole record before offering a correction. */
export function HistorySession({ entry, close }: Props) {
  const { value, failed, retry } = useDryer(entry.place.code);
  const session = value?.sessions.find((item) => item.id === entry.id && item.status === "recorded");
  if (session) return <HistoryEditor {...entry.place} session={session} failed={failed} close={close} />;
  return (
    <SpoolDialog title="Correct session" detail={entry.place.name} onClose={close}>
      {failed ? (
        <Banner>
          This session could not be read.{" "}
          <button type="button" className="text-link" onClick={retry}>
            Try again
          </button>
        </Banner>
      ) : (
        <p>{value ? "This session is no longer available." : "Loading…"}</p>
      )}
      <button type="button" className="pill secondary" onClick={close}>
        Close
      </button>
    </SpoolDialog>
  );
}

/** A stream refresh must never upgrade the revision underneath the draft. */
function HistoryEditor({ session, ...props }: Parameters<typeof ReviewSession>[0]) {
  const [opened] = useState(session);
  return <ReviewSession {...props} session={opened} />;
}
