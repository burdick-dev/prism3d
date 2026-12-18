import { ApiClients } from "./api-clients/section";
import { Appearance } from "./appearance";
import { HomeAssistant } from "./home-assistant/section";
import { People } from "./people/section";
import { ProjectsSettings } from "./projects/section";
import { SignInSettings } from "./sign-in/section";
import { SpoolmanAccess } from "./spoolman/section";
import { TailscaleSettings } from "./tailscale/section";
import { TrustedProxies } from "./trusted-proxies/section";

export function Settings() {
  return (
    <>
      <SignInSettings />
      <People />
      <Appearance />
      <HomeAssistant />
      <ApiClients />
      <SpoolmanAccess />
      <TrustedProxies />
      <TailscaleSettings />
      <ProjectsSettings />
    </>
  );
}
