import type { ReactNode } from "react";
import { DialogVisibility } from "../dialog-visibility";
import { PageHeader } from "../ui";
import { AiProviders } from "./ai-providers/section";
import { ApiClients } from "./api-clients/section";
import { Appearance } from "./appearance";
import { SettingsAvailability, useSettingsAvailability } from "./availability";
import { CameraSettings } from "./camera-settings";
import { SettingsColumns } from "./columns";
import { SettingsHeading } from "./heading";
import { HomeAssistant } from "./home-assistant/section";
import { InvoiceModels } from "./invoice-models/section";
import { useSettingsLocation } from "./location";
import { type Category, categories, settingsPath } from "./paths";
import { People } from "./people/section";
import { PrinterDisplaySettings } from "./printer-display";
import { ProjectsSettings } from "./projects/section";
import { SignInSettings } from "./sign-in/section";
import { SpoolmanAccess } from "./spoolman/section";
import { TailscaleSettings } from "./tailscale/section";
import { TrustedProxies } from "./trusted-proxies/section";
import "./settings-page.css";

export function Settings() {
  const { requested, navigation, follow, trackCategoryLink } = useSettingsLocation();
  const { report, missing, omitted } = useSettingsAvailability();
  const active = missing[requested] ? "workshop" : requested;
  const unavailable = categories.find(({ key }) => key === requested && missing[key]);
  return (
    <div className="settings-page">
      <PageHeader title="Settings" />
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
      {unavailable && (
        <p className="settings-unavailable" role="status">
          {unavailable.label} settings are not available here.
        </p>
      )}
      <SettingsAvailability value={report}>
        <CategoryPane active={active} category="workshop">
          <SettingsColumns>
            <SignInSettings />
            <Appearance />
            <People />
            <HomeAssistant />
            <AiProviders />
            <section
              className="settings-card settings-network"
              aria-label="Network"
              hidden={omitted.proxies && omitted.tailscale}
            >
              <SettingsHeading title="Network" scope="Workshop" />
              <TrustedProxies />
              <TailscaleSettings />
            </section>
          </SettingsColumns>
        </CategoryPane>
        <CategoryPane active={active} category="printers">
          <SettingsColumns layoutKey={`${omitted.fleetDisplay}:${omitted.camerasView}`}>
            <PrinterDisplaySettings />
            <CameraSettings />
          </SettingsColumns>
        </CategoryPane>
        <CategoryPane active={active} category="filament">
          <SettingsColumns layoutKey={`${omitted.clients}:${omitted.spoolman}`}>
            <ApiClients />
            <SpoolmanAccess />
            <InvoiceModels />
          </SettingsColumns>
        </CategoryPane>
        <CategoryPane active={active} category="projects">
          <ProjectsSettings />
        </CategoryPane>
      </SettingsAvailability>
    </div>
  );
}

function CategoryPane({ category, active, children }: { category: Category; active: Category; children: ReactNode }) {
  const visible = category === active;
  // Retain editor drafts and their pending requests while showing only the current category.
  return (
    <DialogVisibility value={visible}>
      <div hidden={!visible}>{children}</div>
    </DialogVisibility>
  );
}
