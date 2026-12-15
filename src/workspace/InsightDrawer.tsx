import { Component, createRef, useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { sampleInsights } from '../demo/insights'
import { demoEvidence } from '../demo/evidence'
import type { CitationRef, DataSource } from '../domain/insights'
import type { TrailEvent } from '../domain/events'
import type { SessionProjection, TrailNode } from '../domain/project'
import { getNodeEvidence, resolveCitation } from './evidence'
import { agentError, agentErrorText, workspaceCandidate, type OpenedReference, type SourceLocation } from './agentClient'
import { AgentAnswer } from './AgentAnswer'
import { AgentConversation, AgentReferences, WorkspaceConsent, type TaskAgentProps } from './InsightAgentPanel'
import { interfaceFacts, type FactCard } from './interfaceFacts'
import type { InterfaceAgentState } from './useInsightAgent'
import './insight-drawer.css'

export type InsightDrawerProps = {
  session: SessionProjection
  source: DataSource
  storeId?: string
  events?: readonly TrailEvent[]
  agent?: TaskAgentProps
  settingsOpen?: boolean
  nodeId: string | null
  openSeq: number
  onClose: () => void
  onLocateNode: (nodeId: string) => void
  onRevealEvidence: (ref: CitationRef) => void
}

const widthPreference = 'mindtrail.insight-width'
const minimumWidth = 320
const clampWidth = (value: number) => Math.min(Math.max(Math.round(value), minimumWidth), Math.max(minimumWidth, Math.round(window.innerWidth * 0.7)))
function storedWidth(): number | null {
  try {
    const value = Number(window.localStorage.getItem(widthPreference))
    return Number.isFinite(value) && value > 0 ? clampWidth(value) : null
  } catch { return null }
}

function reachable(session: SessionProjection, from: string, target: string): boolean {
  const seen = new Set([from])
  const pending = [from]
  while (pending.length) {
    const current = pending.shift()!
    for (const edge of session.callEdges) {
      if (edge.from !== current || !session.nodes.has(edge.to) || seen.has(edge.to)) continue
      if (edge.to === target) return true
      seen.add(edge.to)
      pending.push(edge.to)
    }
  }
  return false
}

function FactList({ session, node, source, onLocateNode }: { session: SessionProjection; node: TrailNode; source: DataSource; onLocateNode: (id: string) => void }) {
  const edges = session.callEdges.filter(edge => (edge.from === node.id || edge.to === node.id) && session.nodes.has(edge.from) && session.nodes.has(edge.to))
  const quotes = getNodeEvidence(session, node.id, source).filter(item => item.kind === 'quote')
  return <>
    <h3>事实清单</h3>
    <p>{node.kind === 'api' ? '签名' : node.kind === 'file' ? '路径' : '名称'}：{node.title}</p>
    {node.description && <p>{node.description}</p>}
    <h3>事件原话</h3>
    {quotes.length ? quotes.map(item => <p key={item.id}>{item.text}</p>) : <p>暂无原话</p>}
    <h3>上下游关系</h3>
    {edges.length ? edges.map(edge => {
      const id = edge.from === node.id ? edge.to : edge.from
      return <div key={edge.id}>{edge.to === node.id ? '上游' : '下游'} · <button onClick={() => onLocateNode(id)}>{session.nodes.get(id)!.title}</button></div>
    }) : <p>暂无调用关系</p>}
  </>
}

function eventFields(event: TrailEvent): Array<[string, string]> {
  const fields: Array<[string, string]> = []
  function add(label: string, value: string | undefined) { if (value) fields.push([label, value]) }
  switch (event.type) {
    case 'api.expose':
      add('接口签名', event.payload.signature)
      add('接口类型', event.payload.kind)
      add('用途', event.payload.summary)
      break
    case 'file.change':
      add('文件', event.payload.path)
      add('变更', { create: '新增', modify: '修改', delete: '删除' }[event.payload.action])
      add('用途', event.payload.purpose)
      add('行数变化', `+${event.payload.stats.add} / −${event.payload.stats.del}`)
      break
    case 'call.edge':
      add('调用关系', `${event.payload.from} → ${event.payload.to}`)
      add('关系类型', event.payload.kind === 'calls' ? '调用' : '导入')
      break
    case 'capability.intent':
      add('能力', event.payload.title)
      add('说明', event.payload.summary)
      break
    case 'capability.done':
      add('完成能力', event.payload.id)
      add('说明', event.payload.summary)
      break
    case 'task.start':
      add('任务', event.payload.title)
      add('目标', event.payload.goal)
      add('项目', event.payload.project)
      break
    case 'task.workspace':
      add('上报目录', event.payload.workspaceRoot)
      break
    case 'task.done':
      add('任务完成', event.payload.summary ?? '已完成')
      break
  }
  const payload = event.payload
  add('上报原话', payload.quote)
  add('上下文', payload.context)
  return fields
}

function reportedLocation(event: TrailEvent): SourceLocation | undefined {
  const payload = event.payload
  if (event.type === 'file.change' && event.payload.action === 'delete') return
  if ('path' in payload && payload.path && payload.startLine) {
    return { path: payload.path, startLine: payload.startLine, endLine: payload.endLine ?? payload.startLine }
  }
}

function lineRange(location: SourceLocation) {
  return location.startLine === location.endLine ? String(location.startLine) : `${location.startLine}–${location.endLine}`
}

type Preview = {
  seq: number
  location: SourceLocation
  trigger: HTMLButtonElement
  revision?: string
  load?: () => Promise<OpenedReference>
  result?: OpenedReference
  error?: string
}

function SourcePreview({ preview, onClose, onRetry }: { preview: Preview; onClose: () => void; onRetry: () => void }) {
  const result = preview.result
  const actual = result?.kind === 'source' ? result.location : preview.location
  return <section className="source-preview" aria-label="源码引用">
    <header><h3>源码引用</h3><button autoFocus type="button" className="insight-close" onClick={onClose} aria-label="关闭源码引用">×</button></header>
    <div className="source-location"><strong>{actual.path}</strong><span>L{lineRange(actual)}</span></div>
    {result?.kind === 'source' ? <>
      <pre className="source-code" tabIndex={0} aria-label="源码片段"><code>{result.text.split('\n').map((line, index) =>
        <span className="source-line" key={actual.startLine + index}><span className="source-line-number">{actual.startLine + index}</span><span>{line || ' '}</span></span>
      )}</code></pre>
      {actual.endLine < preview.location.endLine && <p className="source-status">当前可显示至第 {actual.endLine} 行。</p>}
    </> : preview.error || result ? <p role="status" className="source-status">
      {preview.error ?? (result?.kind === 'workspace_required' ? '请在事实页确认工作区和源码授权。' :
        result?.kind === 'source_changed' ? '当前源码已更新。' : '此位置的源码暂不可用。')}
      {' '}<button type="button" onClick={onRetry}>重试</button>
    </p> : <p role="status" className="source-status">正在读取源码…</p>}
  </section>
}

type Anchor = { id: string; offset: number }
class FactScroll extends Component<{ children: ReactNode }> {
  private viewport = createRef<HTMLDivElement>()

  getSnapshotBeforeUpdate(): Anchor | null {
    const viewport = this.viewport.current
    if (!viewport || !viewport.getClientRects().length) return null
    const bounds = viewport.getBoundingClientRect()
    for (const row of viewport.querySelectorAll<HTMLElement>('[data-event-card]')) {
      const rect = row.getBoundingClientRect()
      if (rect.bottom <= bounds.top || rect.top >= bounds.bottom) continue
      return { id: row.dataset.eventCard!, offset: rect.top - bounds.top }
    }
    return null
  }

  componentDidUpdate(_previous: Readonly<FactScroll['props']>, _state: unknown, anchor: Anchor | null) {
    const viewport = this.viewport.current
    if (!viewport || !viewport.getClientRects().length || !anchor) return
    const row = [...viewport.querySelectorAll<HTMLElement>('[data-event-card]')].find(element => element.dataset.eventCard === anchor.id)
    if (row) viewport.scrollTop += row.getBoundingClientRect().top - viewport.getBoundingClientRect().top - anchor.offset
  }

  render() {
    return <div ref={this.viewport} className="insight-body insight-facts">{this.props.children}</div>
  }
}

function EventCard({ card, expanded, toggle, analysis, agent, events, onRevealEvent, onRetry, active, onOpenSource }: {
  card: FactCard
  expanded: boolean
  toggle: () => void
  analysis?: InterfaceAgentState
  agent?: TaskAgentProps
  events: readonly TrailEvent[]
  onRevealEvent: (seq: number, showAnalysis?: boolean) => boolean
  onRetry: () => void
  active: boolean
  onOpenSource: (seq: number, location: SourceLocation, trigger: HTMLButtonElement, load?: Preview['load']) => void
}) {
  const id = useId()
  const [raw, setRaw] = useState(false)
  const { event } = card
  const fields = eventFields(event)
  const location = reportedLocation(event)
  const showLocation = event.type === 'api.expose' || Boolean(location)
  const summary = ('summary' in event.payload && event.payload.summary) || event.payload.quote || fields[0]?.[1]
  const inspection = analysis?.inspection
  const saved = inspection?.analyses.filter(item => item.triggerSeq === event.seq) ?? []
  const current = inspection?.triggerSeq === event.seq
  const pending = current && inspection.missing.length > 0 && !saved.some(item => item.fingerprint === inspection.fingerprint)
  const visibleAnalysis = saved.length > 0 || pending || Boolean(current && analysis?.error)
  const notice = analysis?.error === 'stale_evidence'
  const status = current && analysis?.running ? '正在分析' : current && analysis?.error ? (notice ? '证据已变化' : '需要重试') :
    saved.some(item => item.updated) ? '已有更新' : saved.length ? '已完成' : pending ? '待补充' : ''
  return <article className="event-card" data-event-card={card.id} data-event-seq={event.seq} data-source-active={active}>
    <button type="button" className="event-toggle" aria-expanded={expanded} aria-controls={id} onClick={toggle}>
      <span aria-hidden="true" className="event-chevron">{expanded ? '▾' : '▸'}</span>
      <span className="event-type">{event.type}</span>
      <span className="event-seq">#{event.seq}</span>
      <time dateTime={event.ts} title={event.ts}>{event.ts.slice(11, 19)}</time>
    </button>
    {!expanded && <div className="event-summary">
      <span>{summary}</span>
      {visibleAnalysis && <span className="event-analysis-tag">Agent 分析 · {status}</span>}
    </div>}
    <div className="event-panel" id={id} hidden={!expanded}>
      <dl>
        {fields.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
        {showLocation && <div><dt>实现位置</dt><dd>{location ?
          <button type="button" className="event-source-link" aria-expanded={active} onClick={click => onOpenSource(event.seq, location, click.currentTarget)}>
            {location.path}:{lineRange(location)}
          </button> : ('path' in event.payload && event.payload.path ? `${event.payload.path}（未上报行号）` : '尚未上报')}</dd></div>}
      </dl>
      {event.type === 'api.expose' && inspection && !current && inspection.missing.length > 0 &&
        <button type="button" className="event-source-link" onClick={() => onRevealEvent(inspection.triggerSeq, true)}>
          查看接口补充分析 · #{inspection.triggerSeq}
        </button>}
      <div className="event-raw">
        <button type="button" aria-expanded={raw} aria-controls={`${id}-raw`} onClick={() => setRaw(value => !value)}>原始事件</button>
        <pre id={`${id}-raw`} hidden={!raw}>{raw && JSON.stringify(event, null, 2)}</pre>
      </div>
      {visibleAnalysis && agent && <details className="event-analysis">
        <summary>Agent 分析 · {status}</summary>
        {saved.map(item => <div className="event-analysis-result" key={item.id}>
          <time dateTime={new Date(item.generatedAt).toISOString()}>{new Date(item.generatedAt).toLocaleString()}</time>
          {item.updated && <span className="agent-status">已有更新</span>}
          <AgentAnswer text={item.text} />
          <AgentReferences agent={agent} events={events} onRevealEvent={onRevealEvent} references={item.references} owner={{ kind: 'analysis', id: item.id }}
            onOpenSource={(location, trigger, load) => onOpenSource(event.seq, location, trigger, load)} />
        </div>)}
        {pending && <p>待补充：{inspection.missing.map(item => item === 'purpose' ? '用途' : '实现位置').join('、')}</p>}
        {current && analysis?.running && <p role="status">Agent 正在分析…</p>}
        {pending && !inspection.configured && <p>请先配置模型。 <button type="button" onClick={agent.onSettings}>模型设置</button></p>}
        {pending && inspection.configured && !agent.controller.view(agent.task).workspace?.confirmed && <p>请确认工作区和源码授权。</p>}
        {current && analysis?.error && <p className={notice ? 'agent-status' : 'agent-error'} role="status">{agentErrorText(analysis.error)} <button type="button" onClick={onRetry}>{notice ? '重新检查' : '重试分析'}</button></p>}
      </details>}
    </div>
  </article>
}

function DemoConversation({ session, node, onLocateNode, onRevealEvidence }: {
  session: SessionProjection
  node: TrailNode
  onLocateNode: InsightDrawerProps['onLocateNode']
  onRevealEvidence: InsightDrawerProps['onRevealEvidence']
}) {
  const [expanded, setExpanded] = useState<string | null>(null)
  const insight = sampleInsights.find(item => item.sessionId === session.id && item.nodeId === node.id)
  if (!insight) return <div className="insight-demo">
    <FactList session={session} node={node} source="demo" onLocateNode={onLocateNode} />
  </div>
  return <div className="agent-turns insight-demo">
    <div className="agent-task"><div className="demo-agent-task"><strong>{session.nodes.get('root')?.title}</strong><span>样例解读</span></div></div>
    {insight.sections.map(section => <article className="agent-turn" key={section.title}>
      <div className="agent-user-message">
        <p className="agent-question">{section.title}？</p>
        <p className="agent-turn-context">{node.title}</p>
      </div>
      <div className="agent-reply">
        <span className="agent-reply-label">Agent</span>
        <div className="agent-reply-body">
          <p>{section.text}</p>
          <div className="agent-references">
            {section.citations.map(ref => {
              const item = resolveCitation(session, insight, ref, 'demo')
              const label = ref.kind === 'quote' ? '原话' : ref.kind === 'diff' ? '代码变更' : '源码'
              const key = `${session.id}:${node.id}:${ref.kind}:${ref.id}`
              return <div key={key} className="agent-reference">
                {item ? <button onClick={() => ref.kind === 'src' ? setExpanded(expanded === key ? null : key) : onRevealEvidence(ref)} aria-expanded={ref.kind === 'src' ? expanded === key : undefined}>{label}</button> : <span>{label}（暂不可用）</span>}
                {item && ref.kind === 'src' && expanded === key && <div><div>随包材料 · {item.path} · 第 {item.firstLine} 行</div><pre>{item.text}</pre></div>}
              </div>
            })}
            {section.relatedNodeIds.map(id => {
              const related = session.nodes.get(id)
              return related && reachable(session, node.id, id)
                ? <button key={id} onClick={() => onLocateNode(id)}>{related.title}</button>
                : <span key={id}>{related?.title ?? id}（暂不可用）</span>
            })}
          </div>
        </div>
      </div>
    </article>)}
  </div>
}

const noEvents: TrailEvent[] = []
export function InsightDrawer({ session, source, storeId, events = noEvents, agent, settingsOpen, nodeId, openSeq, onClose, onLocateNode, onRevealEvidence }: InsightDrawerProps) {
  const closeRef = useRef<HTMLButtonElement>(null)
  const drawerRef = useRef<HTMLElement>(null)
  const settingsActive = useRef(settingsOpen)
  const [width, setWidth] = useState<number | null>(storedWidth)
  const widthRef = useRef(width)
  const resizing = useRef(false)
  const applyWidth = (next: number | null) => { widthRef.current = next; setWidth(next) }
  const saveWidth = () => {
    if (widthRef.current === null) return
    try { window.localStorage.setItem(widthPreference, String(widthRef.current)) } catch { /* still applies for this run */ }
  }
  const [preview, setPreview] = useState<Preview | null>(null)
  const restoreSourceFocus = useRef<HTMLButtonElement | null>(null)
  const closeSource = () => {
    restoreSourceFocus.current = preview?.trigger ?? null
    setPreview(null)
  }
  useLayoutEffect(() => {
    if (!preview && restoreSourceFocus.current) {
      const trigger = restoreSourceFocus.current
      restoreSourceFocus.current = null
      if (trigger.getClientRects().length) trigger.focus({ preventScroll: true })
    }
  }, [preview])
  useLayoutEffect(() => { settingsActive.current = settingsOpen }, [settingsOpen])
  const trapFocus = (event: React.KeyboardEvent<HTMLElement>) => {
    if (event.key === 'Escape') { event.stopPropagation(); if (preview && tab === 'facts') closeSource(); else onClose(); return }
    if (event.key !== 'Tab' || window.innerWidth > 1180) return
    const controls = Array.from(drawerRef.current?.querySelectorAll<HTMLElement>('button:not([disabled]), input:not([disabled]), textarea:not([disabled]), summary, [tabindex="0"]') ?? [])
      .filter(control => control.getClientRects().length > 0 && control.tabIndex >= 0 && getComputedStyle(control).visibility === 'visible')
    if (!controls.length) return
    const index = controls.indexOf(document.activeElement as HTMLElement)
    if (event.shiftKey && index <= 0) { event.preventDefault(); controls[controls.length - 1].focus() }
    else if (!event.shiftKey && (index === -1 || index === controls.length - 1)) { event.preventDefault(); controls[0].focus() }
  }
  useLayoutEffect(() => { if (window.innerWidth <= 1180) closeRef.current?.focus() }, [openSeq])
  useLayoutEffect(() => {
    const keepFocus = (event: FocusEvent) => {
      if (!settingsActive.current && window.innerWidth <= 1180 && !drawerRef.current?.contains(event.target as Node)) closeRef.current?.focus()
    }
    document.addEventListener('focusin', keepFocus)
    return () => document.removeEventListener('focusin', keepFocus)
  }, [])
  useLayoutEffect(() => {
    let narrow = window.innerWidth <= 1180
    const onResize = () => {
      const next = window.innerWidth <= 1180
      if (!settingsActive.current && next && !narrow && !drawerRef.current?.contains(document.activeElement)) closeRef.current?.focus()
      narrow = next
    }
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [])
  useLayoutEffect(() => {
    const onResize = () => { if (widthRef.current !== null) applyWidth(clampWidth(widthRef.current)) }
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [])
  const node = nodeId ? session.nodes.get(nodeId) : undefined
  const [tab, setTab] = useState<'facts' | 'agent'>('facts')
  const factsTab = useRef<HTMLButtonElement>(null)
  const agentTab = useRef<HTMLButtonElement>(null)
  const tabId = useId()
  const facts = useMemo(() => nodeId ? interfaceFacts(events, nodeId, { storeId: storeId ?? '', sessionId: session.id }) : [],
    [events, nodeId, session.id, storeId])
  const latest = facts[facts.length - 1]?.event.seq
  const [openCards, setOpenCards] = useState<Set<number>>(() => new Set(latest === undefined ? [] : [latest]))
  const initialized = useRef(latest !== undefined)
  const [reveal, setReveal] = useState<{ seq: number; showAnalysis: boolean } | null>(null)
  const shownNode = useRef(nodeId)
  useLayoutEffect(() => {
    if (shownNode.current === nodeId) return
    shownNode.current = nodeId
    initialized.current = latest !== undefined
    setOpenCards(new Set(latest === undefined ? [] : [latest]))
    setReveal(null)
  }, [nodeId, latest])
  useLayoutEffect(() => {
    if (!initialized.current && latest !== undefined) {
      initialized.current = true
      setOpenCards(new Set([latest]))
    }
  }, [latest])
  useLayoutEffect(() => {
    if (!reveal || tab !== 'facts') return
    const card = drawerRef.current?.querySelector(`[data-event-seq="${reveal.seq}"]`)
    const details = reveal.showAnalysis && card?.querySelector<HTMLDetailsElement>('details.event-analysis')
    if (details) {
      details.open = true
      details.scrollIntoView?.({ block: 'start' })
      details.querySelector('summary')?.focus({ preventScroll: true })
      return
    }
    card?.scrollIntoView?.({ block: 'nearest' })
    card?.querySelector('button')?.focus({ preventScroll: true })
  }, [reveal, tab])
  const chooseTab = (next: 'facts' | 'agent') => {
    setTab(next)
    if (next === 'agent' && tab !== 'agent' && agent) {
      void agent.controller.loadTurns(agent.task)
      void agent.controller.refreshWorkspace(agent.task)
    }
  }
  const revealEvent = (seq: number, showAnalysis = false) => {
    if (!facts.some(card => card.event.seq === seq)) return false
    setTab('facts')
    setOpenCards(previous => new Set(previous).add(seq))
    setReveal({ seq, showAnalysis })
    return true
  }
  const analysis = node && agent?.controller.view(agent.task).interfaces.get(node.id)
  const workspace = agent?.controller.view(agent.task).workspace
  const candidate = workspaceCandidate(workspace, session.workspaceCandidate)
  const revision = workspace?.confirmed?.revision
  const visiblePreview = tab === 'facts' ? preview : null
  const openSource = async (seq: number, location: SourceLocation, trigger: HTMLButtonElement, load?: Preview['load']) => {
    const request = { seq, location, trigger, revision, load }
    setPreview(request)
    const update = (result: Pick<Preview, 'result' | 'error'>) => {
      setPreview(current => current === request ? { ...request, ...result } : current)
    }
    try {
      if (source === 'demo') {
        const material = demoEvidence.find(item => item.kind === 'src' && item.sessionId === session.id &&
          item.path === location.path && item.releasedAtSeq <= session.lastSeq && item.firstLine !== undefined &&
          location.startLine >= item.firstLine && location.endLine < item.firstLine + item.text.split('\n').length)
        update({ result: material?.firstLine === undefined ? { kind: 'unavailable' } : {
          kind: 'source', location,
          text: material.text.split('\n').slice(location.startLine - material.firstLine, location.endLine - material.firstLine + 1).join('\n'),
        } })
      } else if (agent) {
        const result = await (load ? load() : agent.controller.client.readEventSource(agent.task, seq))
        update({ result })
        if (result.kind === 'workspace_required') void agent.controller.refreshWorkspace(agent.task)
      } else {
        update({ error: '请在 MindTrail 桌面端打开任务以读取本机源码。' })
      }
    } catch (error) {
      update({ error: agentErrorText(agentError(error)) })
    }
  }
  const displayedPreview = visiblePreview && source === 'real' && visiblePreview.revision !== revision
    ? { ...visiblePreview, error: '工作区授权已更新，请重新读取。', result: undefined } : visiblePreview
  const onRetry = () => { if (agent && node) agent.controller.retryAnalysis(agent.task, node.id) }
  return <aside ref={drawerRef} onKeyDown={trapFocus} className="insight-drawer" data-source-open={Boolean(visiblePreview)} aria-label="节点解读"
    style={width === null ? undefined : { '--insight-width': `${width}px` } as React.CSSProperties}>
    <div className="insight-resizer" aria-hidden="true"
      onPointerDown={event => { event.preventDefault(); event.currentTarget.setPointerCapture(event.pointerId); resizing.current = true }}
      onPointerMove={event => { if (resizing.current) applyWidth(clampWidth(window.innerWidth - event.clientX)) }}
      onPointerUp={() => { if (resizing.current) { resizing.current = false; saveWidth() } }}
      onPointerCancel={() => { resizing.current = false }} />
    <header className="insight-header">
      <div>
        <strong>节点解读</strong>
        <div className="insight-heading">
          {node?.kind === 'api' ? (
            <details key={node.id} className="insight-signature">
              <summary title={node.title}>
                <span>{node.title.replace(/^([^(]+)\((?!\))[\s\S]+$/, '$1(…)')}</span>
              </summary>
              <code tabIndex={0}>{node.title}</code>
            </details>
          ) : <span title={node?.title}>{node?.title ?? '暂无节点'}</span>}
          {node && <button onClick={() => onLocateNode(node.id)}>图中定位</button>}
        </div>
      </div>
      <button ref={closeRef} className="insight-close" onClick={onClose} aria-label="关闭解读">×</button>
    </header>
    {node ? <>
      <div className="insight-tabs" role="tablist" aria-label="解读视图" onKeyDown={event => {
        if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return
        event.preventDefault()
        const next = event.key === 'Home' ? 'facts' : event.key === 'End' ? 'agent' : tab === 'facts' ? 'agent' : 'facts'
        chooseTab(next)
        const target = next === 'facts' ? factsTab : agentTab
        target.current?.focus()
      }}>
        <button ref={factsTab} type="button" id={`${tabId}-facts-tab`} role="tab" aria-selected={tab === 'facts'} aria-controls={`${tabId}-facts`} tabIndex={tab === 'facts' ? 0 : -1} onClick={() => chooseTab('facts')}>事实</button>
        <button ref={agentTab} type="button" id={`${tabId}-agent-tab`} role="tab" aria-selected={tab === 'agent'} aria-controls={`${tabId}-agent`} tabIndex={tab === 'agent' ? 0 : -1} onClick={() => chooseTab('agent')}>Agent</button>
      </div>
      <div className="insight-fact-view" id={`${tabId}-facts`} role="tabpanel" aria-labelledby={`${tabId}-facts-tab`} hidden={tab !== 'facts'}>
      <FactScroll key={nodeId}>
        <h3 className="insight-section-title" aria-label="事实清单">实时接收</h3>
        {agent && (!workspace?.confirmed || candidate && candidate.root !== workspace.confirmed.root) &&
          <WorkspaceConsent agent={agent} session={session} />}
        {node.kind === 'api' && !facts.some(card => card.event.type === 'call.edge') && <p className="insight-empty">调用关系尚未上报</p>}
        {facts.length === 0 && <p className="insight-empty">尚未上报相关事件。</p>}
        {analysis?.error && !analysis.inspection && agent && <p role="status" className={analysis.error === 'stale_evidence' ? 'agent-status' : 'agent-error'}>{agentErrorText(analysis.error)} <button type="button" onClick={onRetry}>{analysis.error === 'stale_evidence' ? '重新检查' : '重试分析'}</button></p>}
        <div className="event-cards">
          {facts.map(card => <EventCard key={card.id} card={card} expanded={openCards.has(card.event.seq)}
            toggle={() => {
              if (!openCards.has(card.event.seq) && agent && node.kind === 'api') agent.controller.prioritize(agent.task, node.id)
              setOpenCards(current => {
                const next = new Set(current)
                if (next.has(card.event.seq)) next.delete(card.event.seq)
                else next.add(card.event.seq)
                return next
              })
            }} analysis={analysis} agent={agent} events={events} onRevealEvent={revealEvent} onRetry={onRetry}
            active={preview?.seq === card.event.seq} onOpenSource={(seq, location, trigger, load) => { void openSource(seq, location, trigger, load) }} />)}
        </div>
      </FactScroll>
      {displayedPreview && <SourcePreview key={displayedPreview.seq} preview={displayedPreview} onClose={closeSource}
        onRetry={() => { void openSource(displayedPreview.seq, displayedPreview.location, displayedPreview.trigger, displayedPreview.load) }} />}
      </div>
      <div id={`${tabId}-agent`} role="tabpanel" aria-labelledby={`${tabId}-agent-tab`} className="insight-body insight-agent" hidden={tab !== 'agent'}>
        {source === 'demo' ? <DemoConversation session={session} node={node} onLocateNode={onLocateNode} onRevealEvidence={onRevealEvidence} /> :
          agent ? <AgentConversation agent={agent} session={session} drawerNode={node.id} events={events} onRevealEvent={revealEvent} /> : <p>正在连接任务。</p>}
      </div>
    </> : <div className="insight-body"><p>节点尚不可用</p></div>}
  </aside>
}
