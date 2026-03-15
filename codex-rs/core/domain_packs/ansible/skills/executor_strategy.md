# Strategy And Executor Workflow

Read `lib/ansible/executor/task_queue_manager.py`, `lib/ansible/executor/playbook_executor.py`, and the touched strategy/action plugin together.
Preserve handler flush order, include/import scheduling, and serial batching.
When validation fails, debug against the failing handlers or include_import target instead of retrying generic unit tests.
