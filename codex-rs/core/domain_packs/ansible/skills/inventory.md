# Inventory Workflow

Start with `lib/ansible/inventory/manager.py` and the touched inventory plugin.
Preserve host/group graph behavior, then confirm both `ansible-inventory --list` and `ansible-inventory --graph` coverage.
If parsing fails, inspect the parser path and graph-building logic before broad retries.
