# Module And Module Utils Workflow

Start with the changed module, related `module_utils`, and `lib/ansible/executor/module_common.py`.
Run `validate-modules` before claiming the change is safe, then follow with targeted unit or integration coverage.
Treat shared `module_utils` edits as potentially transitive across many modules.
