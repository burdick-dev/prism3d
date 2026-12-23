import { type MouseEventHandler, useContext, useEffect, useId, useRef, useState } from "react";
import { DialogVisibility } from "../../dialog-visibility";
import { signInReturn } from "../../workshop/prusa/notices";
import { PrusaAccounts } from "../../workshop/prusa/prusa";
import { useSectionAvailability } from "../availability";
import { SettingsHeading } from "../heading";
import { focusSettingsTarget } from "../location";
import { settingsPath } from "../paths";
import { CommunityAccounts } from "../projects/community-accounts";
import { callbackNotice, useCommunityAccount } from "../projects/use-community-account";
import "./accounts.css";

type Shortcut = { onOpen?: MouseEventHandler<HTMLAnchorElement> | undefined };

export function AccountsShortcut({ onOpen }: Shortcut) {
  const heading = useId();
  return (
    <section className="settings-card accounts-shortcut" aria-labelledby={heading}>
      <SettingsHeading id={heading} title="Connected accounts" scope="Your profile">
        Manage your printer and model site accounts in General.
      </SettingsHeading>
      <a href={settingsPath("accounts")} onClick={onOpen}>
        Manage connected accounts
      </a>
    </section>
  );
}

function readReturn() {
  const community = new URLSearchParams(window.location.search).getAll("community");
  return { prusa: signInReturn("general"), notice: callbackNotice(community), returning: community.length > 0 };
}

type Hints = ReturnType<typeof readReturn>;

export function ConnectedAccounts({ visit, targeted = false }: { visit: number | null; targeted?: boolean }) {
  // Settings cleans the URL before paint, even when this tab has not yet been visible.
  const [hints, setHints] = useState<Hints | undefined>(readReturn);
  const card = useRef<HTMLElement>(null);
  const heading = useId();
  useEffect(() => {
    if (visit !== null) setHints(undefined);
  }, [visit]);
  useEffect(() => {
    if (targeted && card.current) return focusSettingsTarget(card.current, "start");
    return undefined;
  }, [targeted]);
  // Keep the card in the column layout while private content resets between visits.
  return (
    <section
      ref={card}
      tabIndex={-1}
      id="connected-accounts"
      className="settings-card connection-list"
      aria-labelledby={heading}
    >
      <SettingsHeading title="Connected accounts" id={heading} scope="Your profile">
        Only you can see and use these connections.
      </SettingsHeading>
      {visit !== null && <PersonalAccounts key={visit} hints={hints} />}
    </section>
  );
}

function PersonalAccounts({ hints }: { hints?: Hints | undefined }) {
  const active = useContext(DialogVisibility);
  const [opened, setOpened] = useState(active);
  const community = useCommunityAccount(hints?.notice);
  // Library remains available if MyMiniFactory is its only working integration.
  useSectionAvailability("community", community.unavailable);
  const [returning] = useState(hints?.returning ?? false);
  useEffect(() => {
    if (active) setOpened(true);
  }, [active]);
  if (!active && !opened) return null;
  return (
    <>
      <PrusaAccounts callback={hints?.prusa ?? {}} />
      <CommunityAccounts state={community} returning={returning} />
      <p className="quiet">Public search and manual imports work without an account.</p>
    </>
  );
}
