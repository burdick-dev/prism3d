import { Appearance } from "./appearance";
import { HomeAssistant } from "./home-assistant/section";
import { People } from "./people/section";
import { ProjectsSettings } from "./projects/section";
import { IdentityProviders } from "./providers/section";

export function Settings() {
  return (
    <>
      <IdentityProviders />
      <People />
      <Appearance />
      <HomeAssistant />
      <ProjectsSettings />
    </>
  );
}
