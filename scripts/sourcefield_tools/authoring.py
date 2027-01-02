"""Present authored files in the shape of the resolved configuration."""

from __future__ import annotations

from sourcefield_tools.artifacts import require

CURRENT = 3


def _distributions(authored: dict) -> dict:
    """Version 2 of the resolved shape only says that distributions exist."""
    items = authored.get("distributions", [])

    return {"schema_version": 2, "distributions": items} if items else {"schema_version": 1}


def _import(entry: dict, organization: str) -> dict:
    """Apply the documented defaults for the identity, the revision and the path."""
    if "repository" not in entry:
        require("path" in entry and "ref" not in entry, "invalid organization import")
        return {"id": entry.get("id", organization), "source": {"kind": "local", "path": entry["path"]}}

    repository = entry["repository"]

    return {
        "id": entry.get("id", repository.split("/")[0]),
        "source": {
            "kind": "remote", "repository": repository, "ref": entry.get("ref", "main"),
            "path": entry.get("path", "config/organization.toml"),
        },
    }


def profile_view(authored: dict) -> dict:
    """Return the authored facts that the resolved configuration must repeat."""
    require(authored.get("schema_version") == CURRENT, "unsupported configuration format")

    readme = authored["readme"]
    owners = [authored["owner"]] if "owner" in authored else authored.get("owners", [])
    items = authored.get("distributions", [])
    if len(owners) == 1:
        items = [dict(item, domain=item.get("domain") or owners[0]["id"]) for item in items]

    return {
        **_distributions({"distributions": items}),
        "profile": authored["profile"],
        "render": dict(readme, width=readme.get("width", 1800)),
        "imports": [_import(item, authored["profile"]["organization"]) for item in authored.get("imports", [])],
        "domains": owners,
        "projects": authored.get("projects", []),
    }


def organization_view(authored: dict) -> dict:
    """Return the identity and distributions of an organization file."""
    require(authored.get("schema_version") == CURRENT, "unsupported configuration format")

    return {**_distributions(authored), "id": authored["organization"]["id"]}
