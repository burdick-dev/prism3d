"""Build a broken copy of a valid fixture, so each test changes exactly one thing."""

import copy


def changed(data: object, *path: str | int, to: object) -> object:
    """A deep copy with the value at this path replaced, or added."""
    broken = copy.deepcopy(data)
    target = broken
    for step in path[:-1]:
        target = target[step]  # type: ignore[index]
    target[path[-1]] = to  # type: ignore[index]
    return broken


def without(data: object, *path: str | int) -> object:
    """A deep copy with the value at this path removed."""
    broken = copy.deepcopy(data)
    target = broken
    for step in path[:-1]:
        target = target[step]  # type: ignore[index]
    del target[path[-1]]  # type: ignore[attr-defined]
    return broken


def added(data: object, *path: str | int, item: object) -> object:
    """A deep copy with one more item at the end of the list at this path."""
    broken = copy.deepcopy(data)
    target = broken
    for step in path:
        target = target[step]  # type: ignore[index]
    target.append(item)  # type: ignore[attr-defined]
    return broken
