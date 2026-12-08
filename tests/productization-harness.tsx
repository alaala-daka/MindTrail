import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { mockIPC } from '@tauri-apps/api/mocks'
import App from '../src/App'
import type { TrailEvent } from '../src/domain/events'
import type { AgentContext, AgentReference, Analysis, TaskKey, Turn, WorkspaceView } from '../src/workspace/agentClient'
import type { GatewayClient } from '../src/workspace/gateway'

const root = 'C:\\work\\repo'
const stamp = (seq: number) => new Date(Date.UTC(2026, 11, 7, 4, 0, seq)).toISOString()
function event(session: string, seq: number, type: TrailEvent['type'], payload: TrailEvent['payload'], ts = stamp(seq)): TrailEvent {
  return { v: 1, session, seq, ts, type, payload } as TrailEvent
}
const api = (id: string, signature: string) => ({ id, kind: 'http' as const, capabilityId: 'cap', signature })
const alpha = api('alpha', 'GET /alpha')
const events = {
  a: [
    event('a', 1, 'task.start', { title: '任务 A', goal: '验收事实与对话', project: 'fixture' }),
    event('a', 2, 'task.workspace', { workspaceRoot: root }),
    event('a', 3, 'capability.intent', { id: 'cap', title: '路由' }),
    event('a', 4, 'api.expose', alpha),
    event('a', 5, 'api.expose', { ...api('beta', 'GET /beta'), summary: '读取状态', path: 'src/beta.ts', startLine: 1 }),
    event('a', 6, 'file.change', { id: 'impl', capabilityId: 'cap', path: 'src/alpha.ts', action: 'modify', purpose: '记录实现', stats: { add: 2, del: 0 } }),
    event('a', 7, 'call.edge', { from: 'alpha', to: 'impl', kind: 'calls' }),
    ...Array.from({ length: 24 }, (_, index) => event('a', index + 8, 'api.expose', { ...alpha, quote: `第 ${index + 1} 次上报`, context: '可实时阅读的接口证据。' })),
  ],
  c: [
    event('c', 1, 'task.start', { title: '任务 C', goal: '验证任务隔离', project: 'fixture' }),
    event('c', 2, 'capability.intent', { id: 'cap', title: '路由' }),
    event('c', 3, 'api.expose', { ...api('gamma', 'GET /gamma'), summary: '隔离任务', path: 'src/gamma.ts', startLine: 1 }),
  ],
}
const sessions = events as Record<string, TrailEvent[]>
const subscriptions = new Set<(session: string) => void>()
const gateway: GatewayClient = {
  status: async () => ({ status: 'ready', store_id: 'fixture-db' }),
  sessions: async () => ({ store_id: 'fixture-db', sessions: [
    { session: 'a', title: '任务 A', project: 'fixture', status: 'open', last_seq: events.a.length },
    { session: 'c', title: '任务 C', project: 'fixture', status: 'open', last_seq: events.c.length },
  ] }),
  events: async (session, since, limit) => ({ store_id: 'fixture-db', page: {
    events: sessions[session].slice(since, since + limit), last_seq: sessions[session].length, status: 'open',
  } }),
  subscribe: async callback => { subscriptions.add(callback); return () => { subscriptions.delete(callback) } },
}

const file: AgentReference = { kind: 'source', id: 'source', location: { path: 'src/alpha.ts', startLine: 4, endLine: 5 } }
const analysisRefs: AgentReference[] = [{ kind: 'event', id: 'edge', seq: 7, nodeId: 'alpha' }, file]
const binding = new Map<string, NonNullable<WorkspaceView['confirmed']>>()
const saved = new Map<string, Analysis>()
const turns = new Map<string, Turn>()
const promises = new Map<string, (turn: Turn) => void>()
const invocations: { cmd: string; data: unknown }[] = []
let configured = false
let model: string | null = null
let statusSource: 'source' | 'source_changed' = 'source'
let analysisFailure: string | undefined
let revision = 0
const provider = () => ({ configured, provider: configured ? 'openai_compatible' : null, model, endpoint_origin: configured ? 'https://model.example.invalid' : null })
const view = (task: TaskKey): WorkspaceView => ({
  candidate: task.sessionId === 'a' ? { root, seq: 2 } : null,
  confirmed: binding.get(task.sessionId) ?? null,
})
function completeTurn(requestId: string, stopped = false) {
  const running = turns.get(requestId)
  if (!running) return
  const result: Turn = stopped
    ? { ...running, status: 'cancelled', error: 'cancelled' }
    : { ...running, status: 'done', answer: `任务 ${running.context.sessionId} · ${running.context.nodeId} 的回答 <script>fixture</script>`,
        references: [{ kind: 'event', id: 'beta', seq: 5, nodeId: 'beta' }] }
  turns.set(requestId, result)
  promises.get(requestId)?.(result)
  promises.delete(requestId)
}

mockIPC((cmd, args) => {
  invocations.push({ cmd, data: cmd === 'configure_semantic' ? null : args })
  const data = args as { task?: TaskKey; context?: AgentContext; root?: string; candidateSeq?: number | null;
    model?: string; requestId?: string; message?: string; fingerprint?: string; referenceId?: string; seq?: number }
  const { context, requestId } = data ?? {}
  const task = data?.task ?? context
  switch (cmd) {
    case 'connection_status': return { producer_available: false, producer_path: null, data_path: root, gateway: { status: 'ready' } }
    case 'semantic_status': return provider()
    case 'semantic_settings': return configured ? { base_url: 'https://model.example.invalid/v1', model, has_saved_key: true } : null
    case 'configure_semantic': configured = true; model = data.model!; binding.clear(); return provider()
    case 'insight_workspace': return view(task!)
    case 'confirm_insight_workspace':
      if (!configured || task!.sessionId === 'a' && data.candidateSeq !== null && (data.root !== root || data.candidateSeq !== 2)) {
        return Promise.reject('invalid_workspace')
      }
      binding.set(task!.sessionId, { root: data.root!, revision: String(++revision) })
      return view(task!)
    case 'inspect_interface': {
      const current = context!.nodeId === 'alpha'
      const complete = !current || sessions[context!.sessionId].slice(0, context!.prefixSeq).some(item => item.type === 'api.expose' && item.payload.id === 'alpha' && item.payload.summary)
      const row = saved.get(context!.nodeId)
      return { fingerprint: complete ? 'filled' : 'initial', missing: complete ? [] : ['purpose', 'implementation'],
        triggerSeq: current ? 7 : context!.prefixSeq, analyses: row ? [{ ...row, updated: complete }] : [], configured, workspace: view(task!) }
    }
    case 'analyze_interface': {
      if (analysisFailure) { const error = analysisFailure; analysisFailure = undefined; return Promise.reject(error) }
      if (!binding.has(task!.sessionId) || !configured) return Promise.reject('workspace_required')
      const row: Analysis = { id: 'analysis-alpha', triggerSeq: 7, fingerprint: data.fingerprint!, generatedAt: 1796616000000,
        text: 'Agent 补充了接口用途和实现位置。', references: analysisRefs, updated: false }
      saved.set(context!.nodeId, row)
      return row
    }
    case 'list_agent_turns': return [...turns.values()].filter(turn => turn.context.sessionId === task!.sessionId)
    case 'send_agent_turn': {
      if (!binding.has(task!.sessionId)) return Promise.reject('workspace_required')
      const turn: Turn = { context: context!, requestId: requestId!, user: data.message!, status: 'running', error: null, answer: null, references: [] }
      turns.set(requestId!, turn)
      return new Promise<Turn>(resolve => promises.set(requestId!, resolve))
    }
    case 'cancel_agent_request': completeTurn(requestId!, true); return null
    case 'read_event_source':
      if (!binding.has(task!.sessionId)) return { kind: 'workspace_required' }
      if (task!.sessionId === 'a' && data.seq === 33) return { ...file, text: 'const status = 204\nreturn status' }
      return { kind: 'unavailable' }
    case 'read_agent_reference':
      if (data.referenceId === 'edge') return { kind: 'event', seq: 7 }
      if (data.referenceId === 'beta') return { kind: 'event', seq: 5 }
      if (!binding.has(task!.sessionId)) return { kind: 'workspace_required' }
      return statusSource === 'source_changed' ? { kind: statusSource } : { ...file, text: 'function alpha() {\n  return 204\n}' }
    default: return Promise.reject(`unknown fixture command ${cmd}`)
  }
})

Object.assign(window, { insightFixture: {
  invocations,
  insertBackdated() {
    const seq = events.a.length + 1
    events.a.push(event('a', seq, 'api.expose', { ...alpha, quote: '补读的旧时间事件' }, '2026-12-07T12:00:09.5+08:00'))
    subscriptions.forEach(notify => notify('a'))
  },
  fillEvidence() {
    events.a.push(event('a', events.a.length + 1, 'api.expose', { ...alpha, summary: '返回状态。', path: 'src/alpha.ts', startLine: 4, endLine: 5 }))
    subscriptions.forEach(notify => notify('a'))
  },
  changeSource() { statusSource = 'source_changed' },
  failNextAnalysis() { analysisFailure = 'transport' },
  completeTurn(session: string) {
    const running = [...turns.values()].find(turn => turn.context.sessionId === session && turn.status === 'running')
    if (running) completeTurn(running.requestId)
  },
} })

createRoot(document.getElementById('root')!).render(<StrictMode><App client={gateway} desktopOverride /></StrictMode>)
