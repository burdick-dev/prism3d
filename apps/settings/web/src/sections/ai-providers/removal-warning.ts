import type { Provider } from "./responses";

/** The consequence disclosed before removing a provider, independent of its wording. */
export function removalWarning({ shared, kind }: Pick<Provider, "shared" | "kind">) {
  if (shared) {
    return {
      code: "remove_shared_service",
      text: "This shared local service is removed for everyone in the workshop. Invoice-model choices on it are removed for everyone who chose one. If that removes someone’s preferred model, their backup becomes the preferred model.",
    };
  }
  const signIn = kind === "chatgpt";
  const credential = signIn ? "sign-in" : "key";
  return {
    code: signIn ? "delete_saved_sign_in" : "delete_saved_key",
    text: `You stop using this connection, and its saved ${credential} is deleted. Your invoice-model choices on it are removed. If that removes your preferred model, your backup becomes the preferred model. Nobody else is affected.`,
  };
}
