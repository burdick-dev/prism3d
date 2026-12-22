// HTTP outcomes for happy-dom's real stylesheet loading. No test makes a network request.
export const stylesheetReplies = new Map<string, number | Promise<number>>();
