import { useEffect, useReducer, useRef, useState } from 'react'
import type { CitationRef } from '../domain/insights'
import type { SessionProjection, TrailNode } from '../domain/project'
import { getNodeEvidence } from './evidence'
import type { ProviderStatus, SemanticClient, SemanticContext, SemanticEvidence } from './semantic'
import { contextKey, semanticReducer } from './semanticState'

const errors: Record<string, string> = {
  not_configured: '尚未配置 AI 服务。',
  invalid_config: 'AI 服务配置无效。',
  gateway_unavailable: '本地任务数据暂不可用。',
  identity_changed: '任务库已变化，请重新准备。',
  invalid_context: '预览已过期，请重新准备。',
  invalid_workspace: '请输入有效的本地工作区绝对路径。',
  input_too_large: '所选证据范围过大。',
  insufficient_evidence: '现有事件和源码不足以回答这个问题。',
  busy: '请求过多，请稍后重试。',
  cancelled: '分析已取消。',
  timeout: '请求超时，请重试。',
  transport: '无法连接 AI 服务，请重试。',
  unauthorized: '服务未授权，请检查配置。',
  rate_limited: '服务请求受限，请稍后重试。',
  provider_unavailable: 'AI 服务暂不可用，请重试。',
  invalid_output: '服务返回格式不兼容，请更换兼容模型后重试。',
  invalid_reference: '解读引用无效，请重新生成。',
}
const sourceNotes: Record<string, string> = {
  workspace_required: '需要指定本地工作区',
  outside_workspace: '路径超出工作区或指向链接',
  unavailable: '文件无法读取',
  unsupported_text: '文件不是 UTF-8 文本',
  file_too_large: '文件超过读取上限',
  line_unavailable: '指定行无法读取',
  partial_range: '已读取部分行',
  location_limit: '其余位置超过本次读取数量上限',
  input_limit: '超出发送预览大小上限',
}

function errorMessage(error: unknown): string {
  return typeof error === 'string' && errors[error] ? errors[error] : '解读暂不可用，请重试。'
}

function EvidenceDetail({ item }: { item: SemanticEvidence }) {
  const location = item.location
  const label = location
    ? `${location.path}:${location.start_line}${location.end_line === location.start_line ? '' : `–${location.end_line}`}`
    : `${item.kind === 'quote' ? '原话' : 'MCP 事件'} · #${item.seq}`
  return <details className="insight-evidence">
    <summary>{label}</summary>
    {location
      ? <pre aria-label={label}>{item.text.split('\n').map((line, index) =>
        <code key={index}><span aria-hidden="true">{location.start_line + index}</span>{line}</code>)}</pre>
      : <pre>{item.text}</pre>}
  </details>
}

export function ReadOnlyInsight({ session, node, storeId, client, workspaceRoot, onWorkspaceRootChange, onRevealEvidence, onLocateNode }: {
  session: SessionProjection
  node: TrailNode
  storeId: string
  client: SemanticClient
  workspaceRoot?: string
  onWorkspaceRootChange?: (value: string) => void
  onRevealEvidence: (ref: CitationRef) => void
  onLocateNode: (nodeId: string) => void
}) {
  const context: SemanticContext = { store_id: storeId, session_id: session.id, node_id: node.id, prefix_seq: session.lastSeq }
  const [state, dispatch] = useReducer(semanticReducer, { status: 'idle', contextKey: '', requestId: '', generation: 0 })
  const [status, setStatus] = useState<ProviderStatus | null>(null)
  const [statusError, setStatusError] = useState<string | null>(null)
  const [localRoot, setLocalRoot] = useState('')
  const [question, setQuestion] = useState('')
  const generation = useRef(0)
  const active = useRef<string | null>(null)
  const ticket = useRef<{ id: string; context: SemanticContext } | null>(null)
  const root = workspaceRoot ?? localRoot
  const busy = state.status === 'preparing' || state.status === 'generating'
  const pendingPreview = state.status === 'preview' ? state.preview : undefined
  const pinnedPrefix = state.preview?.context.prefix_seq

  useEffect(() => {
    let live = true
    void client.status().then(value => { if (live) setStatus(value) }, error => { if (live) setStatusError(errorMessage(error)) })
    return () => {
      live = false
      generation.current++
      active.current = null
      const owned = ticket.current
      ticket.current = null
      if (owned) void client.release(owned.id, owned.context).catch(() => {})
    }
  }, [client])

  const cancel = () => {
    const owned = ticket.current
    ticket.current = null
    active.current = null
    dispatch({ type: 'invalidate', contextKey: '', generation: ++generation.current })
    if (owned) void client.release(owned.id, owned.context).catch(() => {})
  }

  const prepare = async () => {
    if (active.current || ticket.current) return
    const key = contextKey(context)
    const id = crypto.randomUUID(), gen = ++generation.current
    active.current = id
    dispatch({ type: 'invalidate', contextKey: key, generation: gen })
    dispatch({ type: 'start', status: 'preparing', contextKey: key, requestId: id, generation: gen })
    try {
      const preview = await client.prepare(context, root.trim() || undefined, question.trim() || undefined)
      if (generation.current !== gen || contextKey(preview.context) !== key) {
        await client.release(preview.ticket_id, preview.context)
        if (generation.current === gen) dispatch({ type: 'failed', contextKey: key, requestId: id, generation: gen, error: errors.invalid_context })
        return
      }
      ticket.current = { id: preview.ticket_id, context: preview.context }
      dispatch({ type: 'prepared', contextKey: key, requestId: id, generation: gen, preview })
    } catch (error) {
      dispatch({ type: 'failed', contextKey: key, requestId: id, generation: gen, error: errorMessage(error) })
    } finally {
      if (active.current === id) active.current = null
    }
  }

  const generate = async () => {
    if (!pendingPreview || active.current) return
    const owned = ticket.current
    if (!owned) return
    const id = crypto.randomUUID(), gen = generation.current
    const key = state.contextKey
    active.current = id
    dispatch({ type: 'start', status: 'generating', contextKey: key, requestId: id, generation: gen })
    try {
      if (pendingPreview.expires_at * 1000 <= Date.now()) throw 'invalid_context'
      const result = await client.generate(owned.id, id)
      if (contextKey(result.context) !== key) throw 'invalid_context'
      dispatch({ type: 'resolved', contextKey: key, requestId: id, generation: gen, result })
    } catch (error) {
      dispatch({ type: 'failed', contextKey: key, requestId: id, generation: gen, error: errorMessage(error) })
    } finally {
      if (active.current === id) {
        active.current = null
        ticket.current = null
        void client.release(owned.id, owned.context).catch(() => {})
      }
    }
  }

  const excerpts = state.preview?.evidence.filter(item => item.kind === 'src') ?? []
  const newer = pinnedPrefix !== undefined && session.lastSeq > pinnedPrefix

  return <section className="readonly-insight" aria-label="AI 解读">
    <h3>AI 解读 <span>只读 Agent</span></h3>
    {statusError && <><p role="alert">{statusError}</p><button onClick={() => {
      setStatusError(null)
      void client.status().then(setStatus, error => setStatusError(errorMessage(error)))
    }}>重新检查服务</button></>}
    {status && !status.configured && <p>请在设置中配置 AI 服务。</p>}
    {status?.configured && <form className="insight-form" onSubmit={event => { event.preventDefault(); void prepare() }}>
      <label>本地工作区 <small>可选</small>
        <input value={root} onChange={event => (onWorkspaceRootChange ?? setLocalRoot)(event.target.value)} placeholder="项目目录的绝对路径" title="以 MCP 上报的路径和行号读取源码" disabled={busy || Boolean(pendingPreview)} spellCheck={false} />
      </label>
      <label>想了解什么 <small>可选</small>
        <textarea value={question} onChange={event => setQuestion(event.target.value)} maxLength={1000} rows={2} placeholder="例如：这个接口如何校验请求并返回错误？" disabled={busy || Boolean(pendingPreview)} />
      </label>
      {!busy && !pendingPreview && <button className="insight-primary" type="submit">{newer ? '用最新证据重新解读' : '准备解读'}</button>}
    </form>}
    {state.status === 'error' && <p role="alert">{state.error}</p>}
    {busy && <div><p role="status">{state.status === 'preparing' ? '正在收集 MCP 事件和本地源码…' : '正在分析已确认的证据…'}</p><button onClick={cancel}>取消</button></div>}
    {newer && <p role="status">已有新事件。本次解读使用前 {pinnedPrefix} 条事件。</p>}
    {pendingPreview && <div className="insight-preview">
      <h4>发送预览</h4>
      <p>{pendingPreview.provider} / {pendingPreview.model} · {status?.endpoint_origin}</p>
      <p>事件前缀 #{pendingPreview.context.prefix_seq} · {pendingPreview.event_count} 条相关事件 · {excerpts.length} 段源码</p>
      {pendingPreview.question && <p>问题：{pendingPreview.question}</p>}
      {pendingPreview.source_notes?.map(({ path, seq, reason }) =>
        <p className="insight-source-note" key={`${seq}:${reason}`}>{path} · {sourceNotes[reason] ?? '无法读取'}</p>
      )}
      {excerpts.map(item => <EvidenceDetail key={item.id} item={item} />)}
      <details className="insight-evidence">
        <summary>查看完整发送数据</summary>
        <pre>{JSON.stringify({
          context: pendingPreview.context,
          events: pendingPreview.events,
          evidence: pendingPreview.evidence,
          ...(pendingPreview.question ? { question: pendingPreview.question } : {}),
        }, null, 2)}</pre>
      </details>
      <div className="insight-actions"><button className="insight-primary" onClick={generate}>发送并生成</button><button onClick={cancel}>取消</button></div>
    </div>}
    {state.status === 'ready' && state.result && state.preview && <div className="insight-result">
      <p>AI 解读 · {state.result.provider}/{state.result.model} · 前缀 {state.result.context.prefix_seq}</p>
      {state.result.sections.map((section, index) => <section key={index}>
        <h4>{section.title}</h4>
        <p>{section.text}</p>
        {section.citations.map((ref, citationIndex) => {
          if (ref.session_id !== session.id) return null
          const item = state.preview?.evidence.find(item => item.kind === ref.kind && item.id === ref.id && item.node_id === ref.node_id)
          if (!item) return null
          if (ref.kind === 'quote' && getNodeEvidence(session, ref.node_id, 'real').some(quote => quote.id === ref.id)) {
            return <button key={citationIndex} onClick={() => onRevealEvidence({ kind: 'quote', nodeId: ref.node_id, id: ref.id })}>原话</button>
          }
          return <EvidenceDetail key={citationIndex} item={item} />
        })}
        {section.related_node_ids.filter(id => id !== node.id && session.nodes.has(id)).map(id =>
          <button key={id} onClick={() => onLocateNode(id)}>{session.nodes.get(id)?.title}</button>)}
      </section>)}
    </div>}
  </section>
}
