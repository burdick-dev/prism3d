import { lazy, type ReactNode, Suspense, useState } from "react";
import { useAccess } from "../access";
import { DialogVisibility } from "../dialog-visibility";
import { useFilamentCapabilities, useHomeAssistantApp, useStandaloneFilament } from "../filament/host";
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

const StreamingOverlays = lazy(async () => ({
  default: (await import("./overlays/streaming-overlays")).StreamingOverlays,
}));

function resolveView(requested: SettingsView, missing: Record<Category, boolean>, admin: boolean) {
  const category = requested === "accounts" || requested === "providers" ? "workshop" : requested;
  const active = missing[category] ? "workshop" : category;
  const unavailable = active !== category ? categories.find(({ key }) => key === category) : undefined;
  const overlays =
    admin && active === "printers" && new URLSearchParams(window.location.search).get("view") === "overlays";
  return { active, unavailable, overlays };
}

export function Settings() {
  const admin = useAccess().role === "admin";
  const location = useSettingsLocation();
  const { requested, follow } = location;
  const ingress = useHomeAssistantApp();
  const [policy, setPolicy] = useState<SignInPolicy>(ingress ? "required" : "loading");
  const { report, supported, missing, omitted } = useSettingsAvailability(admin);
  const { active, unavailable, overlays } = resolveView(requested, missing, admin);
  if (overlays) {
    return (
      <Suspense fallback={<p role="status">Loading streaming overlays…</p>}>
        <StreamingOverlays />
      </Suspense>
    );
  }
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
          <GeneralSettings admin={admin} omitted={omitted} requested={requested} onPolicy={setPolicy} />
        </CategoryPane>
        {supported.printers && (
          <CategoryPane active={active} category="printers">
            <PrinterSettings admin={admin} omitted={omitted} />
          </CategoryPane>
        )}
        {supported.filament && (
          <CategoryPane active={active} category="filament">
            <FilamentSettings admin={admin} omitted={omitted} policy={policy} />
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
  const ingress = useHomeAssistantApp();
  return (
    <>
      <PageHeader
        title="Settings"
        action={
          !ingress && (
            <form action="/logout" method="post">
              <button type="submit" className="secondary">
                Sign out
              </button>
            </form>
          )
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

type Sections = { admin: boolean; omitted: ReturnType<typeof useSettingsAvailability>["omitted"] };

function GeneralSettings({
  admin,
  omitted,
  requested,
  onPolicy,
}: Sections & { requested: SettingsView; onPolicy: (policy: SignInPolicy) => void }) {
  const standalone = useStandaloneFilament();
  const ingress = useHomeAssistantApp();
  const localAdmin = admin && !ingress;
  return (
    <>
      <SettingsColumns>
        {localAdmin && <SignInSettings onPolicy={standalone ? onPolicy : undefined} />}
        <Appearance />
        {!ingress && <People />}
        <PersonalIntegrations admin={admin} targeted={requested === "providers"} />
        {!standalone && <WorkshopAccounts targeted={requested === "accounts"} />}
        {localAdmin && <Network omitted={omitted} />}
      </SettingsColumns>
      {standalone && <FilamentRoleNote />}
    </>
  );
}

function PersonalIntegrations({ admin, targeted }: { admin: boolean; targeted: boolean }) {
  const { climate, invoiceAi } = useFilamentCapabilities();
  const ingress = useHomeAssistantApp();
  return (
    <>
      {climate && (admin || ingress) && <HomeAssistant admin={admin} />}
      {invoiceAi && <AiProviders targeted={targeted} />}
    </>
  );
}

function FilamentRoleNote() {
  const ingress = useHomeAssistantApp();
  if (useAccess().role !== "member" || ingress) return null;
  return (
    <p className="quiet">
      Sign-in, people and network are set up by a Filament Admin. Your own devices and recovery codes are yours to
      manage here.
    </p>
  );
}

function Network({ omitted }: Pick<Sections, "omitted">) {
  return (
    <section
      className="settings-card settings-network"
      aria-label="Network"
      hidden={omitted.proxies && omitted.tailscale}
    >
      <SettingsHeading title="Network" scope="Workshop" />
      <TrustedProxies />
      <TailscaleSettings />
    </section>
  );
}

function WorkshopAccounts({ targeted }: { targeted: boolean }) {
  const visit = useAccountVisit();
  return <ConnectedAccounts visit={visit} targeted={targeted} />;
}

function FilamentSettings({ admin, omitted, policy }: Sections & { policy: SignInPolicy }) {
  const standalone = useStandaloneFilament();
  const { invoiceAi } = useFilamentCapabilities();
  const models = invoiceAi && <InvoiceModels />;
  return (
    <SettingsColumns layoutKey={`${policy}:${omitted.clients}:${omitted.spoolman}`}>
      {standalone && models}
      {admin && <ApiClients policy={standalone ? policy : undefined} />}
      {admin && <SpoolmanAccess />}
      {!standalone && models}
    </SettingsColumns>
  );
}

function PrinterSettings({ admin, omitted }: Sections) {
  return (
    <SettingsColumns layoutKey={`${omitted.fleetDisplay}:${omitted.camerasView}:${omitted.printHistory}`}>
      <PrinterDisplaySettings />
      <CameraSettings />
      {admin && (
        <section className="settings-card">
          <SettingsHeading title="Streaming overlays" scope="Workshop">
            Share one printer’s camera and selected details with OBS.
          </SettingsHeading>
          <a className="streaming-settings-link" href={`${settingsPath("printers")}&view=overlays`}>
            Open streaming overlays
          </a>
        </section>
      )}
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
