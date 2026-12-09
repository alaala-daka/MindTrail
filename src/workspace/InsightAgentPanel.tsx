import { useState, type FormEvent } from 'react'
import type { TrailEvent } from '../domain/events'
import type { SessionProjection } from '../domain/project'
import { AgentAnswer } from './AgentAnswer'
import { agentError, agentErrorText, workspaceCandidate, type AgentReference, type OpenedReference, type ReferenceOwner, type SourceLocation, type TaskKey } from './agentClient'
import type { InsightAgent, InsightInput } from './useInsightAgent'

export type TaskAgentProps = {
  controller: InsightAgent
  task: TaskKey
  input: InsightInput | null
  onSettings: () => void
}

export function WorkspaceConsent({ agent, session }: { agent: TaskAgentProps; session: SessionProjection }) {
  const { controller, task, onSettings } = agent
  const view = controller.view(task)
  const [manual, setManual] = useState(false)
  const [root, setRoot] = useState('')
  const candidate = workspaceCandidate(view.workspace, session.workspaceCandidate)
  const confirmed = view.workspace?.confirmed
  const provider = controller.provider
  const candidateMatches = candidate?.root === confirmed?.root
  const confirm = (event: FormEvent) => {
    event.preventDefault()
    if (root.trim()) void controller.confirmWorkspace(task, root.trim(), null)
  }
  return <section className="agent-workspace" aria-label="Agent 工作区">
    <header><h3>工作区与模型</h3>
      {confirmed && <span className="agent-status">已授权</span>}
    </header>
    {provider?.configured ? <p className="agent-provider"><strong>{provider.model}</strong> <span>{provider.endpoint_origin}</span></p> :
      <p className="agent-provider">{controller.providerError ? '无法读取模型配置。' : provider ? '请先配置模型。' : '正在读取模型配置。'} <button type="button" onClick={onSettings}>模型设置</button></p>}
    {confirmed && <p className="agent-root"><span>已确认目录</span><code>{confirmed.root}</code></p>}
    {candidate && (!confirmed || !candidateMatches) && <p className="agent-root"><span>上报目录</span><code>{candidate.root}</code></p>}
    {(!confirmed || (candidate && !candidateMatches) || manual) && <p>确认后，允许模型接收该目录中必要的源码片段。</p>}
    <div className="agent-actions">
      {candidate && (!confirmed || !candidateMatches) && <button type="button" className="insight-primary" disabled={!provider?.configured || view.confirming} onClick={() => { void controller.confirmWorkspace(task, candidate.root, candidate.seq) }}>
        {view.confirming ? '确认中…' : '确认上报目录并授权源码'}
      </button>}
      <button type="button" aria-expanded={manual} onClick={() => setManual(value => !value)}>{manual ? '收起手动输入' : confirmed ? '更换目录' : '手动输入目录'}</button>
    </div>
    {manual && <form className="agent-directory-form" onSubmit={confirm}>
      <label>本机工作区目录<input value={root} onChange={event => setRoot(event.target.value)} placeholder="C:\projects\my-app" required /></label>
      <button className="insight-primary" disabled={!root.trim() || !provider?.configured || view.confirming}>{view.confirming ? '确认中…' : '确认此目录并授权源码'}</button>
    </form>}
    {view.workspaceError && <p role="status" className="agent-error">{agentErrorText(view.workspaceError)}</p>}
  </section>
}

export type ReferenceProps = {
  agent: TaskAgentProps
  events: readonly TrailEvent[]
  onRevealEvent: (seq: number) => boolean
  onOpenSource?: (location: SourceLocation, trigger: HTMLButtonElement, load: () => Promise<OpenedReference>) => void
}

function ReferenceButton({ reference, owner, agent, events, onRevealEvent, onOpenSource }: ReferenceProps & { reference: AgentReference; owner: ReferenceOwner }) {
  const [opened, setOpened] = useState<OpenedReference | null>(null)
  const [active, setActive] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const location = reference.kind === 'source' ? reference.location : null
  const label = reference.kind === 'event' ? `事件 #${reference.seq}` : `${reference.location.path} · ${reference.location.startLine}–${reference.location.endLine} 行`
  async function open() {
    if (active) { setActive(false); setOpened(null); return }
    setLoading(true)
    setError('')
    try {
      const result = await agent.controller.client.readAgentReference(agent.task, owner, reference.id)
      if (result.kind === 'event' && onRevealEvent(result.seq)) return
      setOpened(result)
      setActive(true)
      if (result.kind === 'workspace_required') void agent.controller.refreshWorkspace(agent.task)
    } catch (failure) { setError(agentErrorText(agentError(failure))) }
    finally { setLoading(false) }
  }
  const event = opened?.kind === 'event' ? events.find(item => item.seq === opened.seq && item.session === agent.task.sessionId) : null
  return <div className="agent-reference">
    <button type="button" aria-expanded={onOpenSource && location ? undefined : active} disabled={loading} onClick={event => {
      if (onOpenSource && location) onOpenSource(location, event.currentTarget, () => agent.controller.client.readAgentReference(agent.task, owner, reference.id))
      else void open()
    }} title={location?.path}>{label}</button>
    {error && <p className="agent-error" role="status">{error}</p>}
    {active && opened?.kind === 'source' && <pre>{opened.text}</pre>}
    {active && event && <pre>{JSON.stringify(event, null, 2)}</pre>}
    {active && opened?.kind === 'source_changed' && <p role="status">当前源码已更新</p>}
    {active && opened?.kind === 'workspace_required' && <p role="status">请确认工作区和源码授权后重新打开引用。</p>}
    {active && (opened?.kind === 'unavailable' || opened?.kind === 'event' && !event) && <p role="status">引用暂不可用。</p>}
  </div>
}

export function AgentReferences({ references, owner, ...props }: ReferenceProps & { references: AgentReference[]; owner: ReferenceOwner }) {
  const revision = props.agent.controller.view(props.agent.task).workspace?.confirmed?.revision
  if (!references.length) return null
  return <div className="agent-references" aria-label="证据引用">
    {references.map(reference => <ReferenceButton key={JSON.stringify([reference.id, revision])} {...props} reference={reference} owner={owner} />)}
  </div>
}

export function AgentConversation({ agent, session, drawerNode, events, onRevealEvent }: ReferenceProps & { session: SessionProjection; drawerNode: string }) {
  const { controller, task, input } = agent
  const [message, setMessage] = useState('')
  const view = controller.view(task)
  const nodeId = controller.sendNode(input)
  const nodeTitle = (id: string) => session.nodes.get(id)?.title ?? id
  const running = view.turns.find(turn => turn.status === 'running')
  const confirmed = view.workspace?.confirmed
  const canSend = Boolean(input?.ready && controller.provider?.configured && confirmed && !view.confirming && !running)
  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (canSend && nodeId && controller.sendMessage(task, message, nodeId)) setMessage('')
  }
  return <>
    {confirmed ? <details className="agent-task">
      <summary><strong>{session.nodes.get('root')?.title ?? '当前任务'}</strong><span>工作区已确认</span></summary>
      <WorkspaceConsent agent={agent} session={session} />
    </details> : <WorkspaceConsent agent={agent} session={session} />}
    <div className="agent-turns" aria-label="任务对话">
      {view.turns.length === 0 && <p>可以就当前任务提问，或切换图中的接口后继续追问。</p>}
      {view.turnsError && <p className="agent-error" role="status">{agentErrorText(view.turnsError)} <button type="button" onClick={() => { void controller.loadTurns(task) }}>刷新对话</button></p>}
      {view.turns.map(turn => <article className="agent-turn" key={turn.requestId}>
        <div className="agent-user-message">
          <p className="agent-question">{turn.user}</p>
          <p className="agent-turn-context">{nodeTitle(turn.context.nodeId)}</p>
        </div>
        <div className="agent-reply">
          <span className="agent-reply-label">Agent</span>
          <div className="agent-reply-body">
            {turn.status === 'running' ? <p role="status">正在回答…</p> : <>
              {turn.answer && <AgentAnswer text={turn.answer} />}
              {turn.error && <p className="agent-error" role="status">{agentErrorText(turn.error)} <button type="button" disabled={!canSend || !controller.canRetry(task, turn.context.nodeId)} onClick={() => controller.sendMessage(task, turn.user, turn.context.nodeId)}>重试此问题</button></p>}
              <AgentReferences agent={agent} events={events} onRevealEvent={onRevealEvent} references={turn.references} owner={{ kind: 'turn', id: turn.requestId }} />
            </>}
          </div>
        </div>
      </article>)}
    </div>
    <form className="agent-message-form" onSubmit={submit}>
      {nodeId && nodeId !== drawerNode && <p>本轮发送到 <strong>{nodeTitle(nodeId)}</strong></p>}
      {!nodeId && <p>选择任务地图中的已上报节点后即可提问。</p>}
      {input && !input.ready && <p role="status">正在补读事件，完成后即可提问。</p>}
      <textarea aria-label="向任务 Agent 提问" value={message} onChange={event => setMessage(event.target.value)} rows={2} placeholder="向 Agent 提问" />
      <div className="agent-composer-actions">
        <span>只读</span>
        {running ? <button type="button" onClick={() => { void controller.cancelTurn(running) }}>停止</button> :
          <button className="insight-primary" disabled={!canSend || !nodeId || !message.trim() || Array.from(message.trim()).length > 2000}>发送</button>}
      </div>
      {Array.from(message.trim()).length > 2000 && <p role="status" className="agent-error">问题最多 2,000 个字符。</p>}
    </form>
  </>
}
