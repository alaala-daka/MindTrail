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


use super::agent_types::*;

#[tauri::command]
pub(crate) async fn insight_workspace(window:tauri::WebviewWindow,state:tauri::State<'_,Arc<DesktopState>>,service:tauri::State<'_,Arc<SemanticService>>,task: TaskKey)->AgentResult<WorkspaceView>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    service.agent.workspace(&state,task).await
}

#[tauri::command]
pub(crate) async fn confirm_insight_workspace(window:tauri::WebviewWindow,state:tauri::State<'_,Arc<DesktopState>>,service:tauri::State<'_,Arc<SemanticService>>,task: TaskKey, root: String, candidate_seq: Option<u64>)->AgentResult<WorkspaceView>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    service.agent.confirm(&state,task,root,candidate_seq).await
}

#[tauri::command]
pub(crate) async fn inspect_interface(window:tauri::WebviewWindow,state:tauri::State<'_,Arc<DesktopState>>,service:tauri::State<'_,Arc<SemanticService>>,context: AgentContext)->AgentResult<Inspection>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    service.agent.inspect(&state,context).await
}

#[tauri::command]
pub(crate) async fn analyze_interface(window:tauri::WebviewWindow,state:tauri::State<'_,Arc<DesktopState>>,service:tauri::State<'_,Arc<SemanticService>>,context: AgentContext, fingerprint: String, request_id: String)->AgentResult<Analysis>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    service.agent.analyze(&state,context,fingerprint,request_id).await
}

#[tauri::command]
pub(crate) async fn list_agent_turns(window:tauri::WebviewWindow,state:tauri::State<'_,Arc<DesktopState>>,service:tauri::State<'_,Arc<SemanticService>>,task: TaskKey)->AgentResult<Vec<Turn>>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    service.agent.turns(&state,task).await
}

#[tauri::command]
pub(crate) async fn send_agent_turn(window:tauri::WebviewWindow,state:tauri::State<'_,Arc<DesktopState>>,service:tauri::State<'_,Arc<SemanticService>>,context: AgentContext, request_id: String, message: String)->AgentResult<Turn>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    service.agent.send(&state,context,request_id,message).await
}

#[tauri::command]
pub(crate) async fn read_agent_reference(window:tauri::WebviewWindow,state:tauri::State<'_,Arc<DesktopState>>,service:tauri::State<'_,Arc<SemanticService>>,task: TaskKey, owner: Owner, reference_id: String)->AgentResult<OpenReference>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    service.agent.reference(&state,task,owner,reference_id).await
}

#[tauri::command]
pub(crate) async fn read_event_source(window: tauri::WebviewWindow, state: tauri::State<'_, Arc<DesktopState>>, service: tauri::State<'_, Arc<SemanticService>>, task: TaskKey, seq: u64) -> AgentResult<OpenReference> {
    require_main(window.label()).map_err(|_| "invalid_context")?;
    service.agent.event_source(&state, task, seq).await
}

#[tauri::command]
pub(crate) async fn cancel_agent_request(window:tauri::WebviewWindow,service:tauri::State<'_,Arc<SemanticService>>,context:AgentContext,request_id:String)->AgentResult<()>{
    require_main(window.label()).map_err(|_|"invalid_context")?;
    // The agent lock is held across the SQLite commit, so waiting for it must not run on the main thread.
    let agent = service.agent.clone();
    tauri::async_runtime::spawn_blocking(move || agent.cancel(context,request_id)).await.map_err(|_|"gateway_unavailable")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn semantic_commands_reject_non_main_window() { assert!(require_main("main").is_ok()); assert_eq!(require_main("other"), Err(SemanticError::InvalidContext)); }
}
