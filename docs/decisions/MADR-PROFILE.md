# Doka MADR Enterprise Profile 1.0 for Sourcefield

Sourcefield uses the [MADR 4.0.0 full template](https://github.com/adr/madr/blob/4.0.0/template/adr-template.md)
with the project requirements below. The profile makes metadata, history, relationships,
sources and confirmation mandatory. Its name identifies the document format and implies no
organizational ownership. Start with the [local template](adr-template.md) and use the
[decision guide](README.md) to find related records.

## Scope and ownership

Record one architectural question per file. Cover choices affecting responsibilities,
public behavior, data formats, provider differences, algorithms, consistency and resource
limits. Describe the rationale and trade-offs here. Link to the maintained contract or guide
for implementation details.

A binding specification still requires implementation and tests. A decision about a
specification should identify a genuine choice, contradiction, requirement for a different
role or explicit compatibility exception. For a nonconforming client, require per-connection
opt-in, retain conforming defaults and test both behaviors.

Write self-contained records for public review. Use accountable people's names, preserve
rejected assumptions and distinguish approval of a choice from permission to perform work.
Keep private planning references, credentials, local paths and consumer-specific plans out
of the repository.

## Files and metadata

Use `docs/decisions/D-NNN-lowercase-version-safe-slug.md`. The slug uses ASCII lowercase
letters, digits, hyphens and version dots. Allocate consecutive unique IDs starting at
`D-001`. Never reuse or renumber a merged ID. Match the filename, metadata ID and
`# D-NNN -- Short decision title`. Use ASCII, LF line endings, a final newline and a blank
line before every heading. Keep the directory README free of a manually maintained index.

Begin with YAML frontmatter. Put each key on one line, exactly once, in this order.

| Key | Required content |
| --- | --- |
| `id` | Record ID in the filename |
| `status` | Current status from the table below |
| `date` | Last decision history date, a valid calendar date in `YYYY-MM-DD` format |
| `decision-makers` | Nonempty list of named people responsible for this decision |
| `consulted` | People actually consulted, or `[]` |
| `informed` | Intended Sourcefield audience, or `[]` |
| `scope` | One bounded decision question |
| `supersedes` | IDs of decisions replaced by this one |
| `superseded-by` | IDs of successors replacing this decision |
| `amends` | IDs of still-valid decisions this one supplements |
| `amended-by` | IDs of decisions supplementing this one |
| `madr-version` | `"4.0.0"` |
| `doka-profile-version` | `"1.0"` |

Use nonempty scalar values and one-line lists with unique entries. Empty relationship lists
are `[]`. Participant lists alone establish neither approval nor notification. Additional
keys may follow only if they add independent information. Put the title in the H1. Use the
frontmatter as the sole source of current metadata. Keep past states in Decision History.

## Record structure

Use every section in the [template](adr-template.md) once, at the shown level and in order.
Additional sections can expand the discussion. Headings in fenced examples are examples only.

- **Context and Problem Statement** gives the problem and its boundaries.
- **Decision Drivers** gives the criteria for comparing alternatives.
- **Considered Options** lists at least two credible choices.
- **Decision Outcome** begins with `Chosen option: "Exact option title", because ...`.
  Use the exact title of a listed option and explain how the choice satisfies the drivers.
- **Consequences** includes concrete benefits and costs with the prefixes `Good, because`
  and `Bad, because`.
- **Confirmation** names repeatable steps, fixtures, expected outcomes and negative or boundary
  cases. Separate planned checks from observed results. For a conditional implementation,
  state whether the trigger has occurred. When it occurs, perform the check and record the
  result. Until then, describe what will trigger the check and how to run it.
- **Pros and Cons of the Options** contains one H3 per option with identical spelling and
  order. Include both `Good, because` and `Bad, because` for each option using the same drivers.
- **More Information** records constraints, follow-up work and relevant context. Include
  **Re-evaluation Triggers**, **Decision History**, **Implementation References** and
  **Sources** as H3 sections. Name observable triggers and link existing repository artifacts
  with relative links. Identify outstanding implementation and evidence separately.

## Status and history

| Status | Meaning | Permitted next statuses |
| --- | --- | --- |
| `proposed` | Under consideration | `accepted`, `rejected` |
| `accepted` | Approved by the responsible people | `implemented`, `deprecated`, `superseded` |
| `implemented` | Accepted and confirmed with relevant, reproducible evidence | `deprecated`, `superseded` |
| `rejected` | Declined before acceptance | None |
| `deprecated` | Retained for history and no longer recommended | None |
| `superseded` | Replaced by a named successor | None |

Use dated list entries in chronological order. Begin with
`- YYYY-MM-DD: Decision recorded with status <status>.` using the actual recording date and
status at that time. A later write-up of a prior decision should preserve known approval
facts without fabricating a proposed stage. Log transitions exactly as
`- YYYY-MM-DD: Status changed from <old> to <new>.` and record material revisions, reviews or
migrations as separate dated events. Retain the original recording date. The last entry's
date and the final status must match the frontmatter.

A passing test cannot grant approval. A review alone cannot confirm implementation.
Before changing to `implemented`, record the checks actually run and their outcomes, with
resolvable evidence for every material claim.

## Relationships

Link related topics normally. For an actual replacement, set the old record to
`superseded`, add at least one successor in `superseded-by` and name the old ID in each
successor's `supersedes`. For an addition, maintain `amends` and `amended-by` reciprocally.
An amendment alone leaves the original status unchanged. Update both histories together.
All IDs must resolve to existing records. Self-references are invalid.

## Sources and evidence

Verify external claims against authoritative, version-matched primary sources. In a decision
record place external URLs only under Sources, one per entry, using HTTPS with a host and
no credentials. Use the actual retrieval date independently of the recording date. The
required forms are shown below.

```markdown
- [Source title](https://example.org/specification) (primary source; retrieved YYYY-MM-DD)
- [Another source][reference] (primary source; retrieved YYYY-MM-DD)

[reference]: https://example.org/another-specification
```

Define each reference label once under Sources and use every definition. The body may refer
to a label. An optional note after the date can describe the limits of the source. Keep
local test and implementation links in Implementation References.

For a repository-only decision use this single line in Sources, with no external entries.

```text
- No external sources; repository evidence only.
```
