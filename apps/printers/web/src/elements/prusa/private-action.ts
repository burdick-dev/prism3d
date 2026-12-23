import type { Mutation } from "@prism3d/shared/runtime";
import { type PrusaEdit, type PrusaTarget, postPrusaAction, prusaAction } from "../../fleet-data/prusa-fleet";

interface Command {
  readonly target: PrusaTarget;
  readonly action: "refresh" | "remove" | PrusaEdit;
  readonly lease: AbortSignal;
}

export const privateAction: Mutation<Command, number> = {
  ...prusaAction,
  async write(input, context) {
    const signal = AbortSignal.any([input.lease, AbortSignal.timeout(30_000)]);
    signal.throwIfAborted();
    const response = await postPrusaAction(input, context, signal);
    signal.throwIfAborted();
    return response.status;
  },
  effects(outcome, input, effects) {
    if (!input.lease.aborted) prusaAction.effects?.(outcome, input, effects);
  },
};
