use std::sync::Arc;
use crate::gateway::desktop::DesktopState;
use super::{service::SemanticService, types::*};

fn require_main(label: &str) -> Result<(), SemanticError> { if label == "main" { Ok(()) } else { Err(SemanticError::InvalidContext) } }

#[tauri::command]
pub(crate) fn semantic_settings(window: tauri::WebviewWindow) -> Result<Option<super::settings::SettingsView>, &'static str> {
    require_main(window.label()).map_err(|_| "invalid_context")?;
    super::settings::view()
}

#[tauri::command]
pub(crate) fn configure_semantic(window: tauri::WebviewWindow, service: tauri::State<'_, Arc<SemanticService>>, base_url: String, model: String, api_key: String) -> Result<ProviderStatus, &'static str> {
    require_main(window.label()).map_err(|_| "invalid_context")?;
    let config = super::settings::save(&base_url, &model, &api_key)?;
    service.configure(Some(config)).map_err(|_| "apply_error")?;
    service.status().map_err(|_| "apply_error")
}

#[tauri::command]
pub(crate) fn semantic_status(window: tauri::WebviewWindow, service: tauri::State<'_, Arc<SemanticService>>) -> Result<ProviderStatus, SemanticError> {
    require_main(window.label())?; service.status()
}

#[tauri::command]
pub(crate) async fn prepare_insight(window: tauri::WebviewWindow, state: tauri::State<'_, Arc<DesktopState>>, service: tauri::State<'_, Arc<SemanticService>>, context: SemanticContext, workspace_root: Option<String>, question: Option<String>) -> Result<Preview, SemanticError> {
    require_main(window.label())?;
    if !service.status()?.configured { return Err(SemanticError::NotConfigured); }
    let question = question.as_deref().map(str::trim).filter(|value| !value.is_empty()).map(str::to_owned);
    if question.as_ref().is_some_and(|value| value.chars().count() > 1000) { return Err(SemanticError::InvalidContext); }
    let workspace_root = workspace_root.filter(|value| !value.trim().is_empty());
    if workspace_root.as_ref().is_some_and(|value| value.len() > 4096) { return Err(SemanticError::InvalidWorkspace); }
    let mut input = state.semantic_snapshot(context).await.map_err(|error| match error.as_str() {
        "invalid_context" => SemanticError::IdentityChanged,
        "invalid_node" | "invalid_events" => SemanticError::InvalidContext,
        "input_too_large" => SemanticError::InputTooLarge,
        _ => SemanticError::GatewayUnavailable,
    })?;
    input.question = question;
    let (input, notes) = tauri::async_runtime::spawn_blocking(move || {
        let notes = super::source::collect(&mut input, workspace_root.as_deref())?;
        Ok::<_, SemanticError>((input, notes))
    }).await.map_err(|_| SemanticError::InvalidWorkspace)??;
    let mut preview = service.prepare(input)?;
    preview.source_notes = notes;
    Ok(preview)
}

#[tauri::command]
pub(crate) async fn generate_insight(window: tauri::WebviewWindow, service: tauri::State<'_, Arc<SemanticService>>, ticket_id: String, request_id: String) -> Result<SemanticResult, SemanticError> {
    require_main(window.label())?; service.generate(&ticket_id, &request_id).await
}

#[tauri::command]
pub(crate) fn cancel_insight(window: tauri::WebviewWindow, service: tauri::State<'_, Arc<SemanticService>>, request_id: String) -> Result<(), SemanticError> {
    require_main(window.label())?; service.cancel(&request_id)
}

#[tauri::command]
pub(crate) fn release_insight(window: tauri::WebviewWindow, service: tauri::State<'_, Arc<SemanticService>>, ticket_id: String, context: SemanticContext) -> Result<(), SemanticError> {
    require_main(window.label())?; service.release(&ticket_id, &context)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn semantic_commands_reject_non_main_window() { assert!(require_main("main").is_ok()); assert_eq!(require_main("other"), Err(SemanticError::InvalidContext)); }
}
