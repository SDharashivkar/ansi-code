# Ansible Domain Pack In Plain English

Codex now ships with a built-in Ansible cheat sheet.

That cheat sheet is called a domain pack. It helps Codex start in the right
part of the repo, remember the main subsystem rules, pick the right checks, and
debug failures in a less random way.

## What It Changes

When you ask Codex to work in an Ansible checkout, it now does this:

1. Looks at the files you mentioned and the files changed in the repo.
2. Guesses which Ansible subsystem the work belongs to.
3. Pulls the matching Ansible guidance from the bundled pack.
4. Reads the suggested hotspot files first.
5. Runs or expects the validators that usually matter for that subsystem.
6. If a command fails, follows an Ansible-specific recovery note instead of
   retrying blindly.

## What The Pack Files Mean

- `manifest.yml`
  - basic metadata and the rule that the pack is only a strong default
- `archetypes.yml`
  - the routing table; says which file patterns or keywords map to which kind
    of Ansible work
- `anchors.json`
  - exact starting points like important files or symbols
- `validators.yml`
  - the minimum checks Codex should run for each kind of change
- `collateral.yml`
  - extra docs, tests, and nearby files that are usually relevant
- `runbooks.yml`
  - what to inspect next when a common failure happens
- `branch_policy.yml`
  - different expectations for `devel` versus `stable-*`
- `environment.yml`
  - what tools are actually available in the current workspace
- `skills/*.md`
  - short workflow notes that get injected for the selected subsystem

## Important Rule

The pack is not treated like law.

If the bundled pack says one thing but the real repo or current command output
says something else, Codex must trust:

- the live code
- the live file layout
- the current symbols
- the current tool output

So the pack helps Codex start smart, but the repo still decides what is true.

## Example

If you change `lib/ansible/plugins/inventory/*`, Codex should bias toward the
inventory archetype. That means it will start with inventory manager and
inventory plugin code, expect inventory-focused validators such as
`ansible-inventory --list` and `--graph`, and use the inventory recovery
runbook if parsing fails.

If you change `lib/ansible/modules/*`, Codex should bias toward the module
archetype. That means it will focus on module code, `module_utils`, and
`module_common.py`, and it will expect `validate-modules` instead of unrelated
checks.

If you change `lib/ansible/vars/*` or `lib/ansible/template/*`, Codex should
bias toward vars and templating. That means it will start with
`VariableManager`, `Templar`, and merge or unsafe-wrapper code, and it will
expect precedence-focused unit or integration coverage instead of unrelated
plugin tests.

If you change connection plugins or `bin/ansible-connection`, Codex should bias
toward connection and transport. That means it will inspect the persistent
connection path, play context, and transport plugin together, then expect
connection-focused validation instead of generic executor checks.

If you change changelog or docsite files, Codex should bias toward docs and
changelog work. That means it will prefer docs-build, rstcheck, and changelog
generation guidance, and it will respect `devel` versus `stable-*` release-note
expectations.

## Why This Exists

Without the pack, Codex has to rediscover Ansible structure from scratch every
turn.

With the pack, it starts with better defaults:

- better file navigation
- better subsystem-aware edits
- better choice of validators
- better debugging when the first attempt fails
