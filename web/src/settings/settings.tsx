import { Appearance } from "./appearance";
import { HomeAssistant } from "./home-assistant/section";
import { People } from "./people/section";
import { SignInSettings } from "./sign-in/section";

export function Settings() {
  return (
    <>
      <SignInSettings />
      <People />
      <Appearance />
      <HomeAssistant />
    </>
  );
}
