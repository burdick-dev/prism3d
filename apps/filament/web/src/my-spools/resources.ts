import type { ReadValue } from "@prism3d/shared/runtime";
import { getOnOrder } from "../data/on-order";
import { keys, readValue, resource, unreadSpools } from "../data/query";
import { getUsedUp } from "../data/spool-changes";
import { getShelf } from "../data/spools";

export const shelfResource = resource(keys.shelf, getShelf);
export const usedUpResource = resource(keys.usedUp, getUsedUp);
export const onOrderResource = resource(keys.onOrder, getOnOrder);

export const spoolRead = <T>(state: ReadValue<T> | undefined) => readValue(state, unreadSpools);
