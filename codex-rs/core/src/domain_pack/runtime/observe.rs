use codex_otel::SessionTelemetry;
use codex_protocol::models::DeveloperInstructions;
use codex_protocol::models::FunctionCallOutputBody;
use codex_protocol::models::FunctionCallOutputPayload;
use codex_protocol::models::ResponseInputItem;
use codex_protocol::models::ResponseItem;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::domain_pack::bundled::bundled_ansible_pack;
use crate::domain_pack::model::RunbookSpec;
use crate::domain_pack::runtime::render::render_completion_prompt;
use crate::domain_pack::runtime::render::render_runbook_prompt;
#[cfg(test)]
use crate::domain_pack::runtime::state::CapabilityStatus;
use crate::domain_pack::runtime::state::DomainTurnState;
use crate::tools::context::ToolPayload;

pub(crate) async fn drain_recovery_messages(
    state: &Mutex<Option<DomainTurnState>>,
) -> Vec<ResponseItem> {
    let mut guard = state.lock().await;
    let Some(state) = guard.as_mut() else {
        return Vec::new();
    };
    let queued = std::mem::take(&mut state.recovery_messages);
    queued
        .into_iter()
        .map(DeveloperInstructions::new)
        .map(ResponseItem::from)
        .collect()
}

pub(crate) async fn take_completion_prompt(
    state: &Mutex<Option<DomainTurnState>>,
) -> Option<ResponseItem> {
    let mut guard = state.lock().await;
    let state = guard.as_mut()?;
    let prompt = completion_prompt_text(state)?;
    Some(ResponseItem::from(DeveloperInstructions::new(prompt)))
}

pub(crate) async fn observe_tool_result(
    state: &Mutex<Option<DomainTurnState>>,
    session_telemetry: &SessionTelemetry,
    tool_name: &str,
    payload: &ToolPayload,
    response: &ResponseInputItem,
) {
    let command = extract_command(tool_name, payload);
    let output_text = response_text(response);
    let success =
        response_success(response).unwrap_or_else(|| infer_success_from_output(&output_text));

    let mut guard = state.lock().await;
    let Some(state) = guard.as_mut() else {
        return;
    };
    let Some(command) = command else {
        return;
    };

    let command_lower = command.to_ascii_lowercase();
    for (validator_id, validator) in &mut state.validator_states {
        if validator
            .command_patterns
            .iter()
            .any(|pattern| command_lower.contains(&pattern.to_ascii_lowercase()))
        {
            validator.executed = true;
            validator.successful = success;
            session_telemetry.counter(
                "codex.domain_pack.validator_observed",
                1,
                &[
                    ("validator", validator_id.as_str()),
                    ("success", if success { "true" } else { "false" }),
                ],
            );
        }
    }

    if success {
        return;
    }

    let output_lower = output_text.to_ascii_lowercase();
    let pack = bundled_ansible_pack();
    for archetype in &state.selected {
        for runbook_id in &archetype.runbook_ids {
            if state.emitted_runbooks.contains(runbook_id) {
                continue;
            }
            let Some(runbook) = pack.runbooks.get(runbook_id) else {
                continue;
            };
            if !runbook_matches(runbook, &command_lower, &output_lower) {
                continue;
            }

            state.emitted_runbooks.insert(runbook_id.clone());
            state
                .recovery_messages
                .push(render_runbook_prompt(runbook_id, runbook, &command));
            session_telemetry.counter(
                "codex.domain_pack.runbook_matched",
                1,
                &[("runbook", runbook_id.as_str())],
            );
        }
    }
}

pub(crate) fn runbook_matches(
    runbook: &RunbookSpec,
    command_lower: &str,
    output_lower: &str,
) -> bool {
    let command_match = runbook.command_patterns.is_empty()
        || runbook
            .command_patterns
            .iter()
            .any(|pattern| command_lower.contains(&pattern.to_ascii_lowercase()));
    let output_match = runbook.output_substrings.is_empty()
        || runbook
            .output_substrings
            .iter()
            .any(|pattern| output_lower.contains(&pattern.to_ascii_lowercase()));
    command_match && output_match
}

fn completion_prompt_text(state: &mut DomainTurnState) -> Option<String> {
    if state.validation_prompt_emitted || !state.high_confidence() {
        return None;
    }
    let missing_runnable = state
        .validator_states
        .iter()
        .filter(|(_, validator)| validator.runnable && !validator.executed)
        .map(|(id, _)| id.clone())
        .collect::<Vec<_>>();
    let blocked = state
        .validator_states
        .iter()
        .filter(|(_, validator)| !validator.runnable && !validator.executed)
        .map(|(id, _)| id.clone())
        .collect::<Vec<_>>();
    if missing_runnable.is_empty() && blocked.is_empty() {
        return None;
    }
    state.validation_prompt_emitted = true;
    Some(render_completion_prompt(state, &missing_runnable, &blocked))
}

fn extract_command(tool_name: &str, payload: &ToolPayload) -> Option<String> {
    match payload {
        ToolPayload::LocalShell { params } => Some(params.command.join(" ")),
        ToolPayload::Function { arguments }
            if matches!(tool_name, "shell_command" | "exec_command" | "shell") =>
        {
            extract_command_from_json(arguments)
        }
        ToolPayload::Custom { input }
            if matches!(tool_name, "shell_command" | "exec_command" | "shell") =>
        {
            extract_command_from_json(input)
        }
        _ => None,
    }
}

fn extract_command_from_json(arguments: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(arguments).ok()?;
    if let Some(command) = parsed.get("command").and_then(Value::as_str) {
        return Some(command.to_string());
    }
    parsed
        .get("cmd")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn response_text(response: &ResponseInputItem) -> String {
    match response {
        ResponseInputItem::FunctionCallOutput { output, .. }
        | ResponseInputItem::CustomToolCallOutput { output, .. } => output_body_to_text(output),
        ResponseInputItem::McpToolCallOutput { output, .. } => output
            .as_function_call_output_payload()
            .body
            .to_text()
            .unwrap_or_else(|| serde_json::to_string(output).unwrap_or_default()),
        ResponseInputItem::ToolSearchOutput { tools, .. } => {
            serde_json::to_string(tools).unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn output_body_to_text(output: &FunctionCallOutputPayload) -> String {
    match &output.body {
        FunctionCallOutputBody::Text(text) => text.clone(),
        FunctionCallOutputBody::ContentItems(items) => items
            .iter()
            .filter_map(|item| match item {
                codex_protocol::models::FunctionCallOutputContentItem::InputText { text } => {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(""),
    }
}

fn response_success(response: &ResponseInputItem) -> Option<bool> {
    match response {
        ResponseInputItem::FunctionCallOutput { output, .. }
        | ResponseInputItem::CustomToolCallOutput { output, .. } => output.success,
        ResponseInputItem::McpToolCallOutput { output, .. } => Some(output.success()),
        _ => None,
    }
}

fn infer_success_from_output(output_text: &str) -> bool {
    if let Some(exit_code) = parse_exit_code(output_text) {
        return exit_code == 0;
    }
    true
}

fn parse_exit_code(output_text: &str) -> Option<i32> {
    for line in output_text.lines() {
        if let Some(value) = line.strip_prefix("Exit code: ")
            && let Ok(exit_code) = value.trim().parse::<i32>()
        {
            return Some(exit_code);
        }
    }
    None
}

#[cfg(test)]
pub(crate) fn render_completion_prompt_for_test(state: &mut DomainTurnState) -> Option<String> {
    completion_prompt_text(state)
}

#[cfg(test)]
pub(crate) fn blocked_validator_capabilities_for_test(state: &DomainTurnState) -> Vec<String> {
    state
        .validator_states
        .values()
        .flat_map(|validator| {
            if validator.runnable {
                Vec::new()
            } else {
                validator.required_capabilities.clone()
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn validator_states_for_test(
    state: &DomainTurnState,
) -> Vec<(String, bool, bool, bool)> {
    state
        .validator_states
        .iter()
        .map(|(validator_id, validator)| {
            (
                validator_id.clone(),
                validator.runnable,
                validator.executed,
                validator.successful,
            )
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn capability_status_name_for_test(
    state: &DomainTurnState,
    capability_id: &str,
) -> Option<String> {
    state
        .capabilities
        .get(capability_id)
        .map(|capability| match capability.status {
            CapabilityStatus::Runnable => "runnable".to_string(),
            CapabilityStatus::Unavailable => "unavailable".to_string(),
        })
}
