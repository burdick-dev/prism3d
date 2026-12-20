import { type MouseEventHandler, useContext, useEffect, useId, useRef, useState } from "react";
import { DialogVisibility } from "../../dialog-visibility";
import { useSectionAvailability } from "../availability";
import { SettingsHeading } from "../heading";
import { settingsPath } from "../paths";
import { CommunityAccounts } from "../projects/community-accounts";
import { callbackNotice, useCommunityAccount } from "../projects/use-community-account";
import { signInReturn } from "./notices";
import { PrusaAccounts } from "./prusa";
import "./accounts.css";

type Shortcut = { library?: boolean; onOpen?: MouseEventHandler<HTMLAnchorElement> };

export function AccountsShortcut({ library, onOpen }: Shortcut) {
  const heading = useId();
  return (
    <section className="settings-card accounts-shortcut" aria-labelledby={heading}>
      <SettingsHeading id={heading} title="Connected accounts" scope="Your profile">
        {library
          ? "Connected accounts are private to your profile and are managed in Settings → General."
          : "Connect a Prusa account or a model site. Only you can see and use your connections."}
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

export function ConnectedAccounts({ visit }: { visit: number | null }) {
  // Settings cleans the URL before paint, even when this tab has not yet been visible.
  const [hints, setHints] = useState<Hints | undefined>(readReturn);
  useEffect(() => {
    if (visit !== null) setHints(undefined);
  }, [visit]);
  return visit === null ? null : <PersonalAccounts key={visit} hints={hints} />;
}

function PersonalAccounts({ hints }: { hints?: Hints }) {
  const active = useContext(DialogVisibility);
  const [opened, setOpened] = useState(active);
  const community = useCommunityAccount(hints?.notice);
  // Library remains available if MyMiniFactory is its only working integration.
  useSectionAvailability("community", community.unavailable);
  const [returning] = useState(hints?.returning ?? false);
  const card = useRef<HTMLElement>(null);
  const heading = useId();
  useEffect(() => {
    if (!active) return;
    setOpened(true);
    if (!returning) card.current?.focus();
  }, [active, returning]);
  if (!active && !opened) return null;
  return (
    <section
      ref={card}
      tabIndex={-1}
      id="connected-accounts"
      className="settings-card connection-list"
      aria-labelledby={heading}
    >
      <SettingsHeading title="Connected accounts" id={heading} scope="Your profile">
        Private to your profile. Nobody else in the workshop can see your accounts, their names, their status or a
        sign-in in progress. Only you can use them. Removing your profile removes its connections.
      </SettingsHeading>
      <PrusaAccounts callback={hints?.prusa ?? {}} />
      <CommunityAccounts state={community} returning={returning} />
      <p className="quiet">
        Search providers are separate. Public search, model details, Open on site and manual import work without an
        account.
      </p>
    </section>
  );
}
