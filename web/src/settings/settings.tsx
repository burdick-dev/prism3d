import { type ReactNode, useState } from "react";
import { useAccess } from "../access";
import { DialogVisibility } from "../dialog-visibility";
import { useStandaloneFilament } from "../filament/host";
import { PageHeader } from "../ui";
import { AiProviders } from "./ai-providers/section";
import { ApiClients } from "./api-clients/section";
import { Appearance } from "./appearance";
import { SettingsAvailability, useSettingsAvailability } from "./availability";
import { CameraSettings } from "./camera-settings";
import { SettingsColumns } from "./columns";
import { ConnectedAccounts } from "./connected-accounts/section";
import { useAccountVisit } from "./connected-accounts/use-account-visit";
import { SettingsHeading } from "./heading";
import { HomeAssistant } from "./home-assistant/section";
import { InvoiceModels } from "./invoice-models/section";
import { useSettingsLocation } from "./location";
import { type Category, categories, type SettingsView, settingsPath } from "./paths";
import { People } from "./people/section";
import { PrintHistorySettings } from "./print-history";
import { PrinterDisplaySettings } from "./printer-display";
import { ProjectsSettings } from "./projects/section";
import { SignInSettings } from "./sign-in/section";
import type { SignInPolicy } from "./sign-in/state";
import { SpoolmanAccess } from "./spoolman/section";
import { TailscaleSettings } from "./tailscale/section";
import { TrustedProxies } from "./trusted-proxies/section";
import "./settings-page.css";

function resolveView(requested: SettingsView, missing: Record<Category, boolean>) {
  const category = requested === "accounts" ? "workshop" : requested;
  const active = missing[category] ? "workshop" : category;
  const unavailable = active !== category ? categories.find(({ key }) => key === category) : undefined;
  return { active, unavailable };
}

export function Settings() {
  const admin = useAccess().role === "admin";
  const standalone = useStandaloneFilament();
  const location = useSettingsLocation();
  const { requested, follow } = location;
  const [policy, setPolicy] = useState<SignInPolicy>("loading");
  const { report, supported, missing, omitted } = useSettingsAvailability(admin, standalone);
  const { active, unavailable } = resolveView(requested, missing);
  return (
    <div className="settings-page">
      <SettingsHeader location={location} missing={missing} active={active} />
      {unavailable && supported[unavailable.key] && (
        <p className="settings-unavailable" role="status">
          {unavailable.label} settings are not available here.
        </p>
      )}
      <SettingsAvailability value={report}>
        <CategoryPane active={active} category="workshop">
          <SettingsColumns>
            {admin && <SignInSettings onPolicy={standalone ? setPolicy : undefined} />}
            <Appearance />
            <People />
            {!standalone && <WorkshopConnections admin={admin} targeted={requested === "accounts"} />}
            {admin && (
              <section
                className="settings-card settings-network"
                aria-label="Network"
                hidden={omitted.proxies && omitted.tailscale}
              >
                <SettingsHeading title="Network" scope="Workshop" />
                <TrustedProxies />
                <TailscaleSettings />
              </section>
            )}
          </SettingsColumns>
        </CategoryPane>
        {supported.printers && (
          <CategoryPane active={active} category="printers">
            <PrinterSettings admin={admin} omitted={omitted} />
          </CategoryPane>
        )}
        {supported.filament && (
          <CategoryPane active={active} category="filament">
            <SettingsColumns layoutKey={`${policy}:${omitted.clients}:${omitted.spoolman}`}>
              {admin && <ApiClients policy={standalone ? policy : undefined} />}
              {admin && <SpoolmanAccess />}
              {!standalone && <InvoiceModels />}
            </SettingsColumns>
          </CategoryPane>
        )}
        {supported.projects && (
          <CategoryPane active={active} category="projects">
            <ProjectsSettings onOpenAccounts={(event) => follow(event, "accounts")} />
          </CategoryPane>
        )}
      </SettingsAvailability>
    </div>
  );
}

function SettingsHeader({
  location: { navigation, follow, trackCategoryLink },
  missing,
  active,
}: {
  location: ReturnType<typeof useSettingsLocation>;
  missing: Record<Category, boolean>;
  active: Category;
}) {
  return (
    <>
      <PageHeader
        title="Settings"
        action={
          <form action="/logout" method="post">
            <button type="submit" className="secondary">
              Sign out
            </button>
          </form>
        }
      />
      <nav ref={navigation} className="settings-categories" aria-label="Settings categories">
        {categories
          .filter(({ key }) => !missing[key])
          .map(({ key, label }) => (
            <a
              key={key}
              ref={trackCategoryLink}
              href={settingsPath(key)}
              aria-current={active === key ? "page" : undefined}
              onClick={(event) => follow(event, key)}
            >
              {label}
            </a>
          ))}
      </nav>
    </>
  );
}

function WorkshopConnections({ admin, targeted }: { admin: boolean; targeted: boolean }) {
  const visit = useAccountVisit();
  return (
    <>
      {admin && <HomeAssistant />}
      <AiProviders />
      <ConnectedAccounts visit={visit} targeted={targeted} />
    </>
  );
}

type PrinterSections = { admin: boolean; omitted: ReturnType<typeof useSettingsAvailability>["omitted"] };

function PrinterSettings({ admin, omitted }: PrinterSections) {
  return (
    <SettingsColumns layoutKey={`${omitted.fleetDisplay}:${omitted.camerasView}:${omitted.printHistory}`}>
      <PrinterDisplaySettings />
      <CameraSettings />
      {admin && <PrintHistorySettings />}
    </SettingsColumns>
  );
}

type Pane = { category: Category; active: Category; children: ReactNode };

function CategoryPane({ category, active, children }: Pane) {
  const visible = category === active;
  // Retain editor drafts and their pending requests while showing only the current category.
  return (
    <DialogVisibility value={visible}>
      <div hidden={!visible}>{children}</div>
    </DialogVisibility>
  );
}
