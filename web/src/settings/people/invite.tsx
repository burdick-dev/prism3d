import { useEffect, useRef } from "react";
import { Button } from "../../ui";
import { day, type NewInvite, signInFirst } from "./people";

/** Keep the one-time result next to its action and reveal it after the list refreshes. */
export function Invite({
  signedIn,
  busy,
  created,
  onInvite,
}: {
  signedIn: boolean;
  busy: boolean;
  created: NewInvite | null;
  onInvite: () => void;
}) {
  const { result, rememberFocus } = useInviteReveal(created, busy);
  if (!signedIn) return <p className="hint">{signInFirst}</p>;
  return (
    <>
      <div className="actions">
        <Button
          type="button"
          aria-disabled={busy}
          onClick={() => {
            if (busy) return;
            rememberFocus();
            onInvite();
          }}
        >
          Create invite code
        </Button>
      </div>
      {created ? (
        <div className="invite-code" role="status" data-code="invite" ref={result}>
          <p>
            Give this code to the person you are inviting. It works once, until {day(created.expires_at)}, and is not
            shown again.
          </p>
          <code>{created.code}</code>
        </div>
      ) : null}
    </>
  );
}

function useInviteReveal(created: NewInvite | null, busy: boolean) {
  const result = useRef<HTMLDivElement>(null);
  const requestFocus = useRef<Element | null>(null);
  useEffect(() => {
    if (!created || busy) return;
    // Reveal the result without stealing focus or scrolling away from a control the caller moved to.
    if (document.activeElement === requestFocus.current) {
      result.current?.scrollIntoView({ block: "nearest" });
    }
    requestFocus.current = null;
  }, [created, busy]);

  return {
    result,
    rememberFocus: () => {
      requestFocus.current = document.activeElement;
    },
  };
}
