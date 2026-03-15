# Ansible Domain Pack

This repository now bundles an Ansible-specific domain pack in
`codex-rs/core/domain_packs/ansible/` and loads it from `codex-core` on every
turn. The pack is a strong default only. Live repo code, symbol lookup, command
results, and current tool output always override bundled metadata.

## Goals

The feature biases Codex toward better Ansible-maintainer behavior in four
areas:

- navigation correctness
- semantic correctness
- verification correctness
- recovery correctness

Navigation is the first hard bias layer. The same schema also feeds
verification, recovery, branch policy, and environment-aware waivers.

## Pack Layout

- `manifest.yml`
  - version and provenance for the pack
  - includes `pack_strength: strong_default` and
    `code_wins_on_conflict: true`
- `archetypes.yml`
  - first-class classifier rules
  - maps file globs, symbols, and keywords to Ansible archetypes
  - stores hotspots, read-first anchors, invariants, validator ids,
    collateral ids, runbook ids, and skill ids
- `anchors.json`
  - canonical file/symbol/line/hash entries for read-first locations
  - used only as a starting point; anchors are revalidated against the live
    checkout before they are trusted
- `validators.yml`
  - minimum validator sets per archetype
  - command-pattern matching used to mark validators as observed
- `collateral.yml`
  - supporting docs, tests, fixtures, and representative files
- `runbooks.yml`
  - failure signatures and the next debugging steps to inject after a failed
    validator or shell command
- `branch_policy.yml`
  - branch-specific guidance, currently `devel` and `stable-*`
- `environment.yml`
  - environment capability map for tools and prerequisites
  - determines whether a validator is runnable or needs an explicit waiver
- `skills/*.md`
  - subsystem workflow notes that are injected for high-confidence archetypes

## Runtime Flow

At turn start, `codex-core` loads the bundled pack from
`core/src/domain_pack/bundled.rs`, then `core/src/domain_pack/runtime/selection.rs`
does the following:

1. Collects the turn text.
2. Collects changed files from `git status --porcelain`.
3. Extracts explicit path tokens from the prompt.
4. Detects the current branch name.
5. Evaluates environment capabilities from `environment.yml`.
6. Scores archetypes with the rule `changed files > explicit paths > symbols > keywords`.
7. Resolves branch policy and revalidates read-first anchors against the live
   repo.
8. Builds validator state for the selected archetypes.

If no archetype matches, Codex behaves normally and no Ansible pack context is
injected.

## Prompt Integration

When an archetype is selected, the runtime injects:

- a developer message containing the selected archetypes, hotspots, anchors,
  invariants, collateral, minimum validators, branch policy, environment
  capability status, and the code-wins precedence rule
- matching `skills/*.md` content for high-confidence archetypes

This happens in the normal turn loop in `core/src/codex.rs` before model
sampling.

## Validator And Waiver Flow

`core/src/tools/registry.rs` forwards observed tool results into
`core/src/domain_pack/runtime/observe.rs`.

That observer:

- extracts shell-like commands from tool payloads
- marks validators as executed when command patterns match
- records whether the observed command succeeded
- matches failed commands against `runbooks.yml`
- emits telemetry counters for validator observations and runbook matches

Before Codex accepts a final answer, the turn loop asks the domain-pack runtime
for a completion prompt:

- if runnable required validators were not observed, Codex injects one targeted
  continuation prompt
- if a validator is blocked by environment capabilities, Codex asks for an
  explicit waiver instead of silently treating the validator as complete

The prompt is emitted once per turn.

## Recovery Flow

When a shell-like command fails and matches a runbook for a selected archetype,
the runtime queues an Ansible-specific recovery prompt. On the next follow-up
request, Codex injects that prompt instead of leaving the model to retry
blindly.

Examples included in the bundled pack:

- inventory parse failures
- vars precedence or templating regressions
- validate-modules failures
- include or handler scheduling regressions
- connection or transport failures
- config dump regressions
- CLI doc or manpage regressions
- docs or changelog generation regressions

## Telemetry

The turn loop and observer emit session counters for:

- `codex.domain_pack.selected`
- `codex.domain_pack.completion_prompt`
- `codex.domain_pack.validator_observed`
- `codex.domain_pack.runbook_matched`

These counters are intended for rollout validation and routing-quality checks.

## Refreshing The Pack

The bundled pack can be regenerated with the new binary:

```bash
cargo run -p codex-core --bin codex-write-ansible-domain-pack -- \
  --repo /path/to/ansible-checkout
```

Optional flags:

- `--out` to write somewhere other than `core/domain_packs/ansible`
- `--source-revision` to override the recorded source revision
- `--generated-at` to override the recorded timestamp

The generator copies the bundled pack structure and refreshes `anchors.json`
from the live Ansible checkout so moved symbols or changed line hashes can be
captured deterministically.

## Tests

Coverage for this feature lives in:

- `core/src/domain_pack/runtime/tests.rs`
  - classifier scoring
  - branch policy
  - capability detection
  - anchor drift
  - validator observation
  - waiver prompting
- `core/src/domain_pack/generator.rs`
  - generator output and skill emission
- `core/tests/suite/domain_pack.rs`
  - turn-level integration tests for inventory, vars/templating, strategy,
    config, module, connection/transport, docs/changelog, and CLI flows
  - negative coverage for unrelated turns and drifted anchors
