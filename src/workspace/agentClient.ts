import { invoke } from '@tauri-apps/api/core'

export type TaskKey = { storeId: string; sessionId: string }
export type AgentContext = TaskKey & { nodeId: string; prefixSeq: number }
export type SourceLocation = { path: string; startLine: number; endLine: number }
export type AgentReference =
  | { kind: 'event'; id: string; seq: number; nodeId: string }
  | { kind: 'source'; id: string; location: SourceLocation }
export type WorkspaceView = { candidate: { root: string; seq: number } | null; confirmed: { root: string; revision: string } | null }
export function workspaceCandidate(workspace: WorkspaceView | undefined, committed: WorkspaceView['candidate'] | undefined) {
  const candidate = workspace?.candidate
  return committed && committed.seq > (candidate?.seq ?? 0) ? committed : candidate
}
export type MissingEvidence = 'purpose' | 'implementation'
export type Analysis = { id: string; triggerSeq: number; fingerprint: string; generatedAt: number; text: string; references: AgentReference[]; updated: boolean }
export type InterfaceInspection = { cached?: boolean; fingerprint: string; triggerSeq: number; missing: MissingEvidence[]; analyses: Analysis[]; configured: boolean; workspace: WorkspaceView }
export type Turn = { requestId: string; context: AgentContext; user: string; status: 'running' | 'done' | 'cancelled' | 'failed'; answer: string | null; references: AgentReference[]; error: string | null }
export type OpenedReference =
  | { kind: 'event'; seq: number }
  | { kind: 'source'; location: SourceLocation; text: string }
  | { kind: 'source_changed' | 'workspace_required' | 'unavailable' }
export type ReferenceOwner = { kind: 'analysis' | 'turn'; id: string }
export type ProviderStatus = { configured: boolean; provider: string | null; model: string | null; endpoint_origin: string | null }
export type SavedSettings = { base_url: string; model: string; has_saved_key: boolean }

export type InsightAgentClient = {
  status(): Promise<ProviderStatus>
  settings(): Promise<SavedSettings | null>
  configure(baseUrl: string, model: string, apiKey: string): Promise<ProviderStatus>
  workspace(task: TaskKey): Promise<WorkspaceView>
  confirmWorkspace(task: TaskKey, root: string, candidateSeq: number | null): Promise<WorkspaceView>
  inspectInterface(context: AgentContext): Promise<InterfaceInspection>
  analyzeInterface(context: AgentContext, fingerprint: string, requestId: string): Promise<Analysis>
  listAgentTurns(task: TaskKey): Promise<Turn[]>
  sendAgentTurn(context: AgentContext, requestId: string, message: string): Promise<Turn>
  cancelAgentRequest(context: AgentContext, requestId: string): Promise<void>
  readAgentReference(task: TaskKey, owner: ReferenceOwner, referenceId: string): Promise<OpenedReference>
  readEventSource(task: TaskKey, seq: number): Promise<OpenedReference>
}

export const insightAgentClient: InsightAgentClient = {
  status: () => invoke('semantic_status'),
  settings: () => invoke('semantic_settings'),
  configure: (baseUrl, model, apiKey) => invoke('configure_semantic', { baseUrl, model, apiKey }),
  workspace: task => invoke('insight_workspace', { task }),
  confirmWorkspace: (task, root, candidateSeq) => invoke('confirm_insight_workspace', { task, root, candidateSeq }),
  inspectInterface: context => invoke('inspect_interface', { context }),
  analyzeInterface: (context, fingerprint, requestId) => invoke('analyze_interface', { context, fingerprint, requestId }),
  listAgentTurns: task => invoke('list_agent_turns', { task }),
  sendAgentTurn: (context, requestId, message) => invoke('send_agent_turn', { context, requestId, message }),
  cancelAgentRequest: (context, requestId) => invoke('cancel_agent_request', { context, requestId }),
  readAgentReference: (task, owner, referenceId) => invoke('read_agent_reference', { task, owner, referenceId }),
  readEventSource: (task, seq) => invoke('read_event_source', { task, seq }),
}

export function agentError(error: unknown): string { return error instanceof Error ? error.message : String(error) }

export function agentErrorText(error: string): string {
  const messages: Record<string, string> = {
    not_configured: '请先配置模型。',
    workspace_required: '请确认工作区和源码授权。',
    invalid_workspace: '无法确认此目录。请检查路径或手动输入本机工作区目录。',
    source_unavailable: '暂时无法读取实现源码。',
    stale_evidence: '接口证据已变化，请重新检查。',
    busy: 'Agent 正在处理请求，请稍后重试。',
    cancelled: '已停止。',
    timeout: '模型请求超时，请重试。',
    transport: '无法连接模型服务，请重试。',
    unauthorized: '模型服务未接受当前密钥，请检查模型设置。',
    rate_limited: '模型服务请求过多，请稍后重试。',
    provider_unavailable: '模型服务暂时不可用，请重试。',
    provider_rejected: '模型服务拒绝了请求，请检查 API 地址、模型 ID 和工具调用支持。',
    invalid_output: '模型响应格式异常，请检查模型是否支持工具调用。',
    output_truncated: '模型输出被截断，请缩小提问范围后重试。',
    answer_too_long: '回答超过 16000 字，请分步提问。',
    empty_answer: '模型未返回正文，纯文本重试也为空。请稍后重试或切换模型。',
    invalid_tool_call: '模型请求的工具或参数无效，请重试或更换模型。',
    tool_limit: '已达到工具调用上限，模型未能完成回答。请指定更小的代码范围。',
    gateway_unavailable: '暂时无法读取任务，请重试。',
    invalid_context: '当前任务或节点无法用于此请求。',
    input_too_large: '相关证据过多，暂时无法完成检查。',
  }
  return messages[error] ?? 'Agent 请求未完成，请重试。'
}
