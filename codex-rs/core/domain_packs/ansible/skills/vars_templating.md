# Vars And Templating Workflow

Read `lib/ansible/vars/manager.py`, `lib/ansible/template/__init__.py`, and the touched merge or unsafe wrapper path together.
Preserve precedence ordering across inventory vars, vars plugins, facts, include_vars, set_fact, extra vars, and magic vars.
When validation fails, debug the narrow VariableManager or Templar path before broad ansible-test retries.
