import { type MouseEventHandler, useEffect, useId, useRef, useState } from "react";
import { useSectionAvailability } from "../availability";
import { SettingsHeading } from "../heading";
import { settingsPath } from "../paths";
import { CommunityAccounts } from "../projects/community-accounts";
import { useCommunityAccount } from "../projects/use-community-account";
import { PrusaAccounts } from "./prusa";
import { useAccountVisit } from "./use-account-visit";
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

export function ConnectedAccounts({ active }: { active: boolean }) {
  const visit = useAccountVisit();
  return visit === null ? null : <PersonalAccounts key={visit} active={active} />;
}

function PersonalAccounts({ active }: { active: boolean }) {
  const community = useCommunityAccount();
  // Library remains available if MyMiniFactory is its only working integration.
  useSectionAvailability("community", community.unavailable);
  const [returning] = useState(() => new URLSearchParams(window.location.search).has("community"));
  const card = useRef<HTMLElement>(null);
  const heading = useId();
  useEffect(() => {
    if (active && !returning) card.current?.focus();
  }, [active, returning]);
  if (!active) return null;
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
      <PrusaAccounts />
      <CommunityAccounts state={community} returning={returning} />
      <p className="quiet">
        Search providers are separate. Public search, model details, Open on site and manual import work without an
        account.
      </p>
    </section>
  );
}
