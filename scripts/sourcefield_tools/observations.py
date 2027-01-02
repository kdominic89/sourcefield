"""Reconcile per-selector source evidence with the effective public inventory."""

from __future__ import annotations

import base64
import hashlib
import json
import re
from datetime import datetime, timedelta

from sourcefield_tools.artifacts import require
from sourcefield_tools.distributions import (
    FAILURES,
    LIVE,
    canonical,
    safe_version,
    valid_identifier,
    valid_subject,
    validate_destination,
)

IMAGE_NAME = re.compile(r"ghcr\.io(?:/[a-z0-9](?:[a-z0-9._-]*[a-z0-9])?){2,}")
IMAGE_VERSION = re.compile(r"v?[0-9]+\.[0-9]+\.[0-9]+")


def timestamp(value: str) -> datetime:
    """Parse an explicit RFC 3339 instant without applying the current machine's clock or timezone."""
    require(isinstance(value, str) and re.fullmatch(
        r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]+)?(?:Z|[+-][0-9]{2}:[0-9]{2})", value
    ), "invalid observation timestamp")

    return datetime.fromisoformat(value)


def _facts(facts: dict) -> None:
    """Bound the normalized facts independently of the untrusted metadata they came from."""
    require(isinstance(facts, dict)
            and not set(facts) - {"deprecated", "digest", "revision", "artifacts", "evidence", "metrics"}
            and type(facts.get("deprecated", False)) is bool, "unrecognized release facts")
    values = [facts[key] for key in ("digest", "revision") if facts.get(key) is not None]
    for field in ("artifacts", "evidence"):
        items = facts.get(field, [])
        require(isinstance(items, list) and len(items) <= 256, "invalid observation list")
        values.extend(items)

    metrics = facts.get("metrics", [])
    require(isinstance(metrics, list) and len(metrics) <= 32, "invalid metrics")
    periods = set()
    for metric in metrics:
        identity = metric["kind"], metric["period"]
        require(set(metric) == {"kind", "period", "value"} and type(metric["value"]) is int
                and 0 <= metric["value"] < 2 ** 64 and identity not in periods, "invalid or duplicate metric")
        periods.add(identity)
        values.extend(identity)

    for value in values:
        require(isinstance(value, str) and 1 <= len(value) <= 512 and value.isascii() and value.isprintable()
                and not re.search(r"://|[<>\\]|authorization:|bearer |github_pat_|gh[pousr]_", value, re.IGNORECASE),
                "unsafe release evidence")


def validate_snapshot(snapshot: dict, providers: dict[str, str] | None = None) -> None:
    """Check both retained and effective snapshots without re-dating historical evidence."""
    schema = snapshot["schema_version"]
    require(type(schema) is int and schema in (1, 2) and (schema == 2 or "observations" not in snapshot),
            "unsupported snapshot schema")
    allowed = {"schema_version", "legacy_observed_at", "observations", "sources", "mode", "fetched_at", "user",
               "organizations", "repositories", "contributions", "private_repository_count", "packages",
               "release_lines", "image_versions", "warnings"}
    require(not set(snapshot) - allowed, "unexpected snapshot fields")
    images = snapshot.get("image_versions", {})
    require(isinstance(images, dict) and all(
        isinstance(version, str) and IMAGE_NAME.fullmatch(name) and IMAGE_VERSION.fullmatch(version)
        for name, version in images.items()), "invalid container image version")
    dates = snapshot.get("legacy_observed_at", {})
    require(isinstance(dates, dict), "invalid legacy observation dates")
    for date in dates.values():
        timestamp(date)

    observations = snapshot.get("observations", [])
    require(isinstance(observations, list) and len(observations) <= 4096, "invalid observation inventory")
    fields = {"distribution", "name", "selector", "version", "status", "observed_at", "authority", "facts", "verified"}
    seen = set()
    providers = providers or {}
    for item in observations:
        require(set(item) - {"fallback_until", "revalidated_at"} == fields, "invalid observation fields")
        require(valid_identifier(item["distribution"]) and valid_subject(item["name"]), "invalid observation identity")
        key = item["distribution"], item["name"], item["selector"]
        provider = providers.get(item["distribution"])
        require(key not in seen and safe_version(item["selector"], provider)
                and re.fullmatch("[a-f0-9]{64}", item["authority"]) and type(item["verified"]) is bool,
                "duplicate or invalid observation")
        seen.add(key)
        instant = timestamp(item["observed_at"])
        if item.get("revalidated_at") is not None:
            checked = timestamp(item["revalidated_at"])
            require(checked >= instant, "revalidation predates original observation")
            instant = checked

        until = timestamp(item["fallback_until"]) if item.get("fallback_until") is not None else None
        if item["status"] == "fallback":
            at = timestamp(snapshot["fetched_at"])
            require(timedelta() <= at - instant < timedelta(hours=36) and (until is None or at < until),
                    "expired fallback evidence")

        _facts(item["facts"])
        if item["status"] in LIVE:
            require(safe_version(item["version"], provider), "invalid observed version")
        else:
            require(item["status"] in FAILURES and not item["verified"] and item["version"] == "",
                    "unavailable observation claims a release")
            if any(item["facts"].values()):
                require(item["status"] == "missing", "unavailable observation has release facts")
                _report(item)


def _single(evidence: list[str], key: str) -> str:
    """Reject duplicate fields, even if both values are identical."""
    prefix = key + ":"
    values = [value.removeprefix(prefix) for value in evidence if value.startswith(prefix)]
    require(len(values) == 1, f"missing or ambiguous {key} evidence")

    return values[0]


def _integrity(digest: str) -> bool:
    """Verify a canonical SHA-512 SRI value including the final padding bits."""
    if not re.fullmatch(r"sha512-[A-Za-z0-9+/]{86}==", digest):
        return False

    payload = digest.removeprefix("sha512-")

    return base64.b64encode(base64.b64decode(payload, validate=True)).decode() == payload


def _authorized(binding: dict, item: dict) -> None:
    """New npm members require the declared scope, immutable origin and captured attribution."""
    policy = binding.get("manifest")
    name = item["name"]
    require(binding["provider"] == "npm" and policy and any(
        name == rule or (rule.endswith("/*") and name.startswith(rule[:-1])) for rule in policy["allowed"]
    ), "unexpected discovery outside manifest authority")
    if item["status"] not in LIVE:
        require(not any(item["facts"].values()), "unavailable npm observation has release facts")
        return

    facts = item["facts"]
    evidence = facts.get("evidence", [])
    source = _single(evidence, "source")
    build = _single(evidence, "build")
    carried = [tag for tag in evidence if tag.startswith("carried:")]
    require(item["verified"] and _integrity(facts.get("digest") or "")
            and re.fullmatch("[0-9a-f]{40}", facts.get("revision") or "")
            and _single(evidence, "npm-sigstore") == "v1"
            and _single(evidence, "repository") == str(policy["repository_id"])
            and re.fullmatch("[0-9a-f]{64}", _single(evidence, "manifest"))
            and safe_version(_single(evidence, "proof"))
            and re.fullmatch("[0-9a-f]{40}", source) and re.fullmatch("[0-9a-f]{40}", build)
            and carried == ([] if source == build else ["carried:v1"]), "unverified automatic promotion")


def _report(item: dict, provider: str | None = None, member: dict | None = None) -> None:
    """A signed listing check can also report absence, even when an installer manifest exists."""
    facts = item["facts"]
    evidence = facts.get("evidence", [])
    missing = item["status"] == "missing"
    report = _single(evidence, "report")
    repository = _single(evidence, "repository")
    require(not item["verified"] and _single(evidence, "github-attestation") == "v1"
            and re.fullmatch("[a-f0-9]{40}", _single(evidence, "producer"))
            and re.fullmatch("[a-f0-9]{40}", report) and re.fullmatch("[1-9][0-9]*", repository)
            and re.fullmatch("[a-f0-9]{64}", facts.get("digest") or "")
            and not facts.get("deprecated") and not facts.get("metrics"),
            "missing or conflicting producer report evidence")
    if member is not None:
        source = member.get("report")
        require(source and repository == str(source["repository_id"]), "producer report repository mismatch")

    listing = [tag for tag in evidence if tag.startswith("listing:")]
    require(listing == (["listing:absent"] if missing else []), "contradictory listing evidence")
    installers = [tag for tag in evidence if tag.startswith("winget:")]
    artifacts = facts.get("artifacts", [])
    revision = facts.get("revision")
    # WHY: A retained source capture may no longer be present in the effective configuration.
    if provider is None:
        provider = "winget" if installers or revision is None else "vscode-marketplace"

    if provider == "vscode-marketplace":
        require(not installers and revision == report and (not missing or not artifacts),
                "extension report revision or listing mismatch")
        return

    require(provider == "winget", "unexpected producer report")
    if missing and not installers:
        require(not artifacts and revision is None, "installer evidence without manifest")
        return

    expected = "winget:manifest-only" if missing else "winget:installer-manifest"
    require(installers == [expected] and re.fullmatch("[a-f0-9]{40}", revision or "")
            and (not missing or item["selector"] not in {"latest", "prerelease"})
            and artifacts and all(re.fullmatch("(?:arm|arm64|x86|x64|neutral):[a-f0-9]{64}", value)
                                  for value in artifacts), "invalid installer manifest evidence")


def _references(bindings: dict, observations: dict) -> None:
    """Check comparable digests only for an independently admitted target version."""
    if not any(binding["provider"] == "mcp-registry" for binding in bindings.values()):
        return

    targets = {}
    servers = []
    for key, items in observations.items():
        provider = bindings[key]["provider"]
        for item in items.values():
            if item["status"] not in LIVE:
                continue

            if provider == "mcp-registry":
                servers.append(item["facts"])
            elif (digest := item["facts"].get("digest")) and digest.startswith("sha256:"):
                identity = provider, canonical(provider, item["name"]), item["version"]
                targets.setdefault(identity, set()).add(digest)

    for facts in servers:
        evidence = facts.get("evidence", [])
        expected = "deprecated" if facts.get("deprecated") else "active"
        require(_single(evidence, "status") == expected, "conflicting MCP lifecycle")
        seen = set()
        for value in evidence:
            if not value.startswith("ref|"):
                continue

            fields = value.split("|")
            require(len(fields) == 5, "invalid MCP reference")
            _, provider, name, version, digest = fields
            require(provider in {"npm", "pypi", "crates-io", "nuget", "ghcr", "docker-hub"}
                    and name == canonical(provider, name) and safe_version(version)
                    and (not digest or re.fullmatch("sha256:[a-f0-9]{64}", digest))
                    and (provider, name) not in seen, "ambiguous or invalid MCP reference")
            seen.add((provider, name))

            # A different version, tag or digest algorithm supplies no comparable evidence.
            if digest:
                hashes = targets.get((provider, name, version))
                require(not hashes or hashes == {digest}, "MCP reference conflicts with admitted target")


def _row(row: dict, binding: dict, member: dict, observed: dict | None) -> None:
    """Require the state to preserve the selected evidence, including absent versions."""
    if observed is None:
        status = "planned" if member.get("planned") else "missing"
        require(row["status"] == status, "unexpected unobserved provider selection")
        return

    if (not member or member.get("planned") or row["selector"] not in (member["selectors"] or ["latest"])
            or observed["verified"]):
        _authorized(binding, observed)

    facts = observed["facts"]
    metrics = facts.get("metrics", []) if row["status"] in LIVE else []
    require(all(observed[key] == row[key] for key in ("status", "version", "verified"))
            and row.get("metrics", []) == metrics
            and facts.get("deprecated", False) == row["deprecated"], "provider row differs from recorded observation")
    if binding["provider"] in {"winget", "vscode-marketplace"}:
        if row["status"] in LIVE or any(facts.values()):
            _report(observed, binding["provider"], member)
    elif row["status"] not in LIVE:
        require(not any(facts.values()), "unexpected producer report")

    if row["status"] in LIVE:
        validate_destination(binding["provider"], row["name"], row["version"], row["url"], facts)


def _binding(binding: dict, observations: dict, section: dict | None) -> None:
    """Compare order after applying promotion and grouping, including unresolved channels."""
    members = {member["name"]: member for member in binding["members"]}
    promoted = {name for (name, _), item in observations.items() if item["verified"]}
    selections = [(name, selector) for name, member in members.items()
                  if not member["planned"] or name not in promoted
                  for selector in (member["selectors"] or ["latest"])]
    explicit = set(selections)
    selections.extend(key for key, item in observations.items() if item["verified"] and key not in explicit)
    selected = set(selections)
    for pair, item in observations.items():
        if pair not in selected:
            require(item["status"] in FAILURES, "unprojected provider observation")
            _authorized(binding, item)

    if not selections:
        require(section is None, "unexpected empty distribution")
        return

    require(section is not None and all(section[field] == binding[field] for field in ("provider", "label", "domain"))
            and section.get("project") == binding.get("project"), "configured section differs")
    rows = section["rows"]
    groups = {}
    for pair in selections:
        member = members.get(pair[0], {})
        evidence = observations.get(pair, {}).get("facts", {}).get("evidence", [])
        display = next((v.removeprefix("group-label:") for v in evidence if v.startswith("group-label:")), "")
        key = next((v.removeprefix("group:") for v in evidence if v.startswith("group:")), "")
        groups[pair] = member.get("group") or display or key

    ranks = {group: rank for rank, group in enumerate(dict.fromkeys(groups.values()))}
    layout = binding["layout"]
    if layout == "auto":
        wide = any(len(row["name"]) > 52 or len(" / ".join(filter(None, (row["selector"], row["version"])))) > 52
                   for row in rows)
        layout = "detailed" if wide else "grouped" if len(ranks) > 1 else "compact"

    require(section["layout"] == layout, "provider layout differs from resolved membership")
    if layout == "grouped":
        selections.sort(key=lambda pair: ranks[groups[pair]])

    require([(row["name"], row["selector"]) for row in rows] == selections,
            "configured member or selector order differs")
    for row, pair in zip(rows, selections):
        member = members.get(pair[0], {})
        require(row["group"] == groups[pair] and row["label"] == (member.get("label") or row["name"])
                and row.get("summary", "") == member.get("summary", ""),
                "configured member presentation differs")
        _row(row, binding, member, observations.get(pair))


def release_rank(config: dict, binding: dict) -> list[int]:
    """Position among the release lines, then among the projects. Unlisted providers come last."""
    order = config.get("presentation", {}).get("order", {})
    ids = {f'section:{binding["id"]}', f'project:{binding.get("project")}'}

    return [next((index for index, entry in enumerate(entries) if entry in ids), len(entries))
            for entries in (order.get("release_lines", []), order.get("projects", []))]


def validate_projection_inputs(config: dict, state: dict, snapshot: dict) -> None:
    """Require the original policy fingerprint even for a correctly rehashed replay envelope."""
    bindings = {binding["id"]: binding for binding in config.get("distributions", []) if binding["enabled"]}
    observations = {key: {} for key in bindings}
    authorities = {
        key: hashlib.sha256(json.dumps(binding, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()
        for key, binding in bindings.items()
    }
    for item in snapshot.get("observations", []):
        key = item["distribution"]
        require(key in bindings and authorities[key] == item["authority"], "observation authority mismatch")
        canonical(bindings[key]["provider"], item["name"])
        observations[key][item["name"], item["selector"]] = item

    sections = {section["id"]: section for section in state.get("sections", [])}
    expected = sorted((key for key in bindings if key in sections), key=lambda key: release_rank(config, bindings[key]))
    require(list(sections) == expected, "configured provider inventory differs")
    for key, binding in bindings.items():
        _binding(binding, observations[key], sections.get(key))

    _references(bindings, observations)
