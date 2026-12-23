// Legacy callers share the host's sign-in rules during the Lit migration (#558).
export {
  joinError,
  loginPath,
  noPasskeys,
  safeNext,
  shouldSkipSignIn,
  signInError,
  signInStart,
} from "../../../host/web/src/sign-in/flow";
