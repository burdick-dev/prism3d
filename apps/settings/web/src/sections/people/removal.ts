import type { Notice, Target } from "./changes";
import type { Confirmation } from "./confirmation";
import type { Passkey, Person } from "./roster";

export interface Removal {
  readonly id: string;
  readonly target: Target;
  readonly title: string;
  readonly detail: string;
}

export function profileRemoval(person: Person): Removal {
  return {
    id: person.id,
    target: "profile",
    title: `Remove ${person.name}?`,
    detail: `${person.name} is signed out at once, and can come back only with a new invite code.`,
  };
}

export function passkeyRemoval(person: Person, passkey: Passkey): Removal {
  return {
    id: passkey.id,
    target: "passkey",
    title: `Remove ${passkey.label}?`,
    detail: `It stops signing in to ${person.name}'s profile at once, and anyone signed in with it is signed out. Their other passkeys still work.`,
  };
}

export function askRemoval(
  confirmation: Confirmation,
  removal: Removal,
  state: { busy: boolean; notice: Notice | undefined; visible: boolean },
  cancel: () => void,
  confirm: () => void,
) {
  return confirmation.view(
    "people",
    {
      ...removal,
      busy: state.busy,
      notice: state.notice,
      action: "Remove",
      waiting: "Removing…",
      cancel,
      confirm,
    },
    state.visible,
  );
}
