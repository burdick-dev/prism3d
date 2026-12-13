import { Appearance } from "./appearance";
import { HomeAssistant } from "./home-assistant/section";
import { IdentityProviders } from "./providers/section";

export function Settings() {
  return (
    <>
      <IdentityProviders />
      <Appearance />
      <HomeAssistant />
    </>
  );
}
