"""Shared checks for the private local database disk in the two Helm packages."""

from tools.packaging.checks import at, index

DATABASE_SECURITY = {"fsGroup": 10001, "fsGroupChangePolicy": "OnRootMismatch"}


def retained_claim(claim: object, volume: object, name: str, source: str, storage_class: object, size: object) -> bool:
    spec = {
        "accessModes": ["ReadWriteOnce"],
        "storageClassName": storage_class,
        "resources": {"requests": {"storage": size}},
    }
    return (
        at(claim, "metadata", "name") == name
        and at(claim, "metadata", "annotations", "helm.sh/resource-policy") == "keep"
        and {key: at(claim, "spec", key) for key in spec} == spec
        and volume == {"name": source, "persistentVolumeClaim": {"claimName": name}}
    )


def claim_mounts(pod: object, source: str) -> dict[str, object]:
    containers = index(at(pod, "initContainers")) | index(at(pod, "containers"))
    return {
        name: mount
        for name, container in containers.items()
        if (mount := at(index(at(container, "volumeMounts")), source)) is not None
    }


def private_directory(setup: object, image: object) -> bool:
    expected = {
        "image": image,
        "command": ["install", "-d", "-m", "0700", "/database/private"],
        "securityContext": {"runAsUser": 10001, "runAsGroup": 10001, "allowPrivilegeEscalation": False},
    }
    return {key: at(setup, key) for key in expected} == expected
