---
id: D-009
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "At what boundary should a failed source be recovered?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-009 -- Isolate provider failures and validate cached evidence

## Context and Problem Statement

Replacing the complete previous snapshot after one provider fails discards fresh observations
elsewhere. An unchanged package name can also mask changed authority. At what boundary should a
failed source be recovered?

## Decision Drivers

- Retain independent successes and protect strict publication
- Bound staleness and invalidate conflicting evidence

## Considered Options

- Recover matching observations independently
- Fall back to the last complete generation

## Decision Outcome

Chosen option: "Recover matching observations independently", because source-level recovery
preserves live observations in permissive mode. Reuse only matching, dated and authorized
public evidence younger than 36 hours at fallback, subject to tighter provider limits.
A daily cadence leaves 12 hours of tolerance. Revalidate online and measure age from the
last successful observation or valid revalidation of the matching representation. Failure
and fallback never extend eligibility. Invalidate changed authority, policy, identity or
visibility, withdrawal and corruption. Keep strict publication atomic with no fallback.
Explicit historical replay retains its original dates and has no live age limit.

An access denial never permits fallback or a credential change. The public
npm registry can return 401 on a scoped package's anonymous dist-tags route
when the package does not exist. Only for this route, check the separate
public package document once under the same identity and deadline. A 404
there establishes missing public metadata. A matching, dated unpublication
document establishes withdrawal. Treat a live document, conflicting identity,
denial or inconclusive diagnostic as invalid. Never infer absence from the
401 itself or retry the denied route.

For a Go pseudo-version without tags, resolve the retraction source via
`@latest` and read that version's `go.mod`. Check the selected pin's own
identity and version independently. A completed check admits the pin
under the normal fallback rules. Earlier pseudo-pin captures without
this evidence require a fresh successful check before reuse.

An exact pin can still have live identity and version evidence when
an auxiliary compatibility file, `@latest` or the separate retraction
file returns 404. Record the unknown retraction status and disallow
fallback from that observation.
A pin cannot use this exception to reverse a known withdrawal. For the
same authority, distribution, module and exact selector, retain the
withdrawal and its original date across inconclusive refreshes. This
negative result supplies no release facts and never qualifies as live
evidence. Only a successful check of the pin and its retraction status
can restore it. A fresh withdrawal can confirm the status again.

HTTP `max-age` controls freshness of the HTTP representation. The application stores
normalized observations separately. Apply the 36-hour rule to these observations,
including a successful local check tied to the exact published capture. Never extend a
signed report this way. Enforce tighter source deadlines. Reject recovery for
`no-store` and `no-cache`. Honor `private` and `must-revalidate` except for these
two narrowly scoped cases involving already admitted public facts.

- GitHub returns `private` for authenticated API responses even when the underlying
  release is public. Do not retain the authenticated body or validator. Allow dated
  recovery of verified public metadata only. Public repository and identity checks,
  anonymous container access and signed report requirements still apply.
- The fixed NuGet service index locates an allowlisted search endpoint. Its
  `must-revalidate` directive governs that routing document. Never reuse that
  restricted body. Enforce the package search response's own directives separately.

Neither exception applies to access denial or a change in visibility.

### Consequences

- Good, because an unavailable provider cannot silently downgrade an unrelated live result.
- Bad, because a partial snapshot must retain dates and statuses at the right granularity.

### Confirmation

Use a controlled clock, two providers and one timeout. Expect the working provider to stay live
and only eligible evidence to fall back. Repeat with strict mode and verify zero promotion. Test
just below, at and above 36 hours. Only the first age may qualify. Test a shorter provider
limit, changed ownership, a bodyless revalidation without a match and an excessive retry delay.

## Pros and Cons of the Options

### Recover matching observations independently

- Good, because authority and policy changes can selectively invalidate stale evidence.
- Bad, because the cache key and diagnostics must distinguish selection from representation.

### Fall back to the last complete generation

- Good, because a single previous generation has a simple consistency boundary.
- Bad, because a partial outage invalidates current results from healthy sources.

## More Information

Check selector recovery and HTTP revalidation separately. An HTTP validator needs its
matching admitted representation. A response without a usable match cannot refresh the
observation. Verify the strict promotion boundary with a mixed set of healthy and failed
providers before treating a successful permissive refresh as release evidence.

### Re-evaluation Triggers

Revisit if the refresh cadence changes, the 36-hour window proves unsuitable or cache reuse
cannot preserve the selected representation.

### Decision History

- 2026-12-29: Decision recorded with status proposed.
- 2026-12-29: Status changed from proposed to accepted.
- 2026-12-29: The approved fallback limit is strictly less than 36 hours.
- 2026-12-29: Linked selector recovery and HTTP revalidation cases.
- 2026-12-29: Distinguished HTTP freshness from eligibility of normalized evidence.
- 2026-12-29: Clarified GitHub and NuGet routing restrictions on public evidence.
- 2026-12-30: Require the latest revision's retractions for untagged Go pin recovery.

### Implementation References

- [Public evidence recovery controls](../../crates/sourcefield-collector/src/providers/transport/tests/policy.rs)

- [Local poll receipts](../../crates/sourcefield-cli/src/polling.rs)

- [Selector recovery and expiry cases](../../crates/sourcefield-collector/src/providers/tests.rs)
- [HTTP representation and revalidation cases](../../crates/sourcefield-collector/src/providers/transport/tests.rs)
- [crates/sourcefield-cli/src/observations.rs](../../crates/sourcefield-cli/src/observations.rs)
- [crates/sourcefield-cli/src/diagnostics.rs](../../crates/sourcefield-cli/src/diagnostics.rs)
- [crates/sourcefield-core/src/registry.rs](../../crates/sourcefield-core/src/registry.rs)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- [HTTP semantics, RFC 9110](https://www.rfc-editor.org/rfc/rfc9110.html) (primary source; retrieved 2026-12-29)
- [HTTP caching, RFC 9111](https://www.rfc-editor.org/rfc/rfc9111.html#section-4.3.4) (primary source; retrieved 2026-12-29)
- [Additional HTTP status codes, RFC 6585](https://www.rfc-editor.org/rfc/rfc6585.html#section-4) (primary source; retrieved 2026-12-29)
