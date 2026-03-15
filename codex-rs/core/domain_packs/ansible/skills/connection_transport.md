# Connection And Transport Workflow

Start with the touched connection plugin, `lib/ansible/plugins/connection/persistent.py`, and `lib/ansible/playbook/play_context.py`.
Preserve handshake, privilege-escalation wrapping, unreachable classification, and persistent socket lifecycle together.
If the first check fails, separate auth or transport setup from remote module execution before changing more code.
