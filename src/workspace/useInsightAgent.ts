import { useLayoutEffect, useMemo, useState } from 'react'
import type { TrailEvent } from '../domain/events'
import { projectSession, type SessionProjection } from '../domain/project'
import { agentError, type AgentContext, type Analysis, type InsightAgentClient, type InterfaceInspection, type ProviderStatus, type TaskKey, type Turn, type WorkspaceView } from './agentClient'
import type { Snapshot } from './gateway'
import { affectedInterfaces } from './interfaceFacts'
import type { WorkspaceState } from './state'

export type InspectionScope = 'interface' | 'background'
export const inspectionScopePreference = 'mindtrail.insight-scope'
export const taskKey = (task: TaskKey) => JSON.stringify([task.storeId, task.sessionId])

export type InterfaceAgentState = {
  inspection?: InterfaceInspection
  running?: boolean
  error?: string
}

type TaskAgentState = {
  workspace?: WorkspaceView
  workspaceError?: string
  confirming?: boolean
  turns: Turn[]
  turnsError?: string
  interfaces: Map<string, InterfaceAgentState>
}

export type InsightInput = {
  task: TaskKey
  events: readonly TrailEvent[]
  session: SessionProjection
  ready: boolean
  background: boolean
  openApi: string | null
  drawerNode: string | null
  selectedNode: string | null
}

export function getInsightInput(state: WorkspaceState, snapshot: Snapshot | null, visible: boolean, scope: InspectionScope, events: readonly TrailEvent[], session: SessionProjection): InsightInput | null {
  const identity = state.identity
  if (!visible || identity.kind !== 'real' || snapshot?.storeId !== identity.storeId || snapshot.selected !== identity.session) return null
  const summary = snapshot.sessions.find(item => item.session === snapshot.selected)
  const terminal = snapshot.status === 'done' || summary?.status === 'done'
  const ready = session.id === identity.session && session.lastSeq > 0 &&
    session.lastSeq >= Math.max(snapshot.watermark, summary?.last_seq ?? 0) &&
    (!terminal || session.status === 'done')
  return {
    task: { storeId: identity.storeId, sessionId: identity.session }, events, session, ready,
    background: scope === 'background',
    openApi: state.insightNodeId && session.nodes.get(state.insightNodeId)?.kind === 'api' ? state.insightNodeId : null,
    drawerNode: state.insightNodeId, selectedNode: state.selectedId,
  }
}

type Job = { context: AgentContext; requestId: string; fingerprint: string; revision: string }
type Lane = { pending: Set<string>; priority?: string; inspectedPrefix: number; inspecting?: { nodeId: string }; job?: Job }
const emptyTask = (): TaskAgentState => ({ turns: [], interfaces: new Map() })

export class InsightAgent {
  provider: ProviderStatus | null = null
  providerError: string | null = null
  private tasks = new Map<string, TaskAgentState>()
  private attempts = new Map<string, { token: string; error: string }>()
  private completed = new Map<string, string>()
  private retiring = new Set<Job>()
  private input: InsightInput | null = null
  private lane: Lane = { pending: new Set(), inspectedPrefix: 0 }
  private workspaceRequests = new Map<string, number>()
  private statusRequest = 0
  private nextWorkspaceRequest = 0
  private authorizationChanges = 0

  constructor(readonly client: InsightAgentClient, private readonly changed: () => void) {}

  view(task: TaskKey): TaskAgentState { return this.tasks.get(taskKey(task)) ?? emptyTask() }

  private patchTask(task: TaskKey, patch: Partial<TaskAgentState>) {
    this.tasks.set(taskKey(task), { ...this.view(task), ...patch })
    this.changed()
  }

  private patchInterface(task: TaskKey, node: string, patch: Partial<InterfaceAgentState>) {
    const interfaces = new Map(this.view(task).interfaces)
    interfaces.set(node, { ...interfaces.get(node), ...patch })
    this.patchTask(task, { interfaces })
  }

  update(input: InsightInput | null) {
    const previous = this.input
    const sameTask = previous && input && taskKey(previous.task) === taskKey(input.task)
    const laneChanged = !sameTask || previous.background !== input.background ||
      (!input.background && previous.openApi !== input.openApi)
    this.input = input
    if (laneChanged) {
      this.stopAnalysis()
      this.lane = { pending: new Set(), inspectedPrefix: 0 }
    }
    if (!input) return
    if (!sameTask) {
      void this.loadTurns(input.task)
      void this.refreshStatus()
    }
    if (!sameTask || previous.session.workspaceCandidate?.seq !== input.session.workspaceCandidate?.seq) {
      void this.refreshWorkspace(input.task)
    }
    this.collect()
    if (laneChanged || (input.openApi && input.openApi !== previous.openApi) ||
      (input.background && !input.openApi && input.selectedNode !== previous.selectedNode)) {
      const target = input.openApi ?? (input.background ? input.selectedNode : null)
      this.lane.priority = undefined
      if (target && input.session.nodes.get(target)?.kind === 'api') this.prioritize(input.task, target)
    }
    this.drain()
  }

  prioritize(task: TaskKey, nodeId: string) {
    const input = this.input
    if (!input || taskKey(input.task) !== taskKey(task) || input.session.nodes.get(nodeId)?.kind !== 'api' ||
      (!input.background && input.openApi !== nodeId)) return
    // Reopening a card may retry an empty completion. Passive updates still respect the failure cache.
    const key = JSON.stringify([task.storeId, task.sessionId, nodeId])
    if (this.attempts.get(key)?.error === 'empty_answer') this.attempts.delete(key)
    this.lane.priority = nodeId
    if (this.lane.job?.context.nodeId === nodeId || this.lane.inspecting?.nodeId === nodeId) return
    this.lane.pending.add(nodeId)
    this.drain()
  }

  private collect() {
    const input = this.input
    if (!input?.ready) return
    const { pending, inspectedPrefix } = this.lane
    const prefix = input.session.lastSeq
    if (prefix === inspectedPrefix) return
    this.lane.inspectedPrefix = prefix
    if (!input.background) {
      if (input.openApi && (!inspectedPrefix || affectedInterfaces(input.events,
        input.events.filter(event => event.seq > inspectedPrefix), new Set([input.openApi])).has(input.openApi))) pending.add(input.openApi)
      return
    }
    const apiIds = new Set([...input.session.nodes.values()].filter(node => node.kind === 'api').map(node => node.id))
    const affected = inspectedPrefix
      ? affectedInterfaces(input.events, input.events.filter(event => event.seq > inspectedPrefix), apiIds)
      : apiIds
    affected.forEach(nodeId => pending.add(nodeId))
    // Keep an opened card's saved analyses and eligibility current.
    if (input.openApi && !this.view(input.task).interfaces.get(input.openApi)?.inspection) pending.add(input.openApi)
  }

  private restartChecks() {
    this.stopAnalysis()
    this.lane.inspectedPrefix = 0
    this.lane.inspecting = undefined
    this.collect()
    this.drain()
  }

  private drain() {
    const input = this.input
    const lane = this.lane
    if (!input?.ready || lane.inspecting || this.authorizationChanges || this.view(input.task).confirming ||
      [...this.retiring].some(job => taskKey(job.context) === taskKey(input.task))) return
    const nodeId = lane.priority && lane.pending.has(lane.priority) ? lane.priority : lane.job
      ? (lane.pending.has(lane.job.context.nodeId) ? lane.job.context.nodeId : undefined)
      : input.openApi && lane.pending.has(input.openApi) ? input.openApi : lane.pending.values().next().value
    if (!nodeId) return
    lane.pending.delete(nodeId)
    const context = { ...input.task, nodeId, prefixSeq: input.session.lastSeq }
    const run = { nodeId }
    lane.inspecting = run
    void this.inspect(input, lane, run, context)
  }

  private async inspect(input: InsightInput, lane: Lane, run: NonNullable<Lane['inspecting']>, context: AgentContext) {
    const task = input.task
    const nodeId = context.nodeId
    const currentRun = () => this.lane === lane && lane.inspecting === run
    const prefixCurrent = () => this.input?.ready && this.input.session.lastSeq === context.prefixSeq
    const attemptKey = JSON.stringify([task.storeId, task.sessionId, nodeId])
    const workspaceRequest = this.workspaceRequests.get(taskKey(task))
    try {
      const received = await this.client.inspectInterface(context)
      if (!currentRun()) return
      if (!prefixCurrent()) { lane.pending.add(nodeId); return }
      const cached = this.view(task).interfaces.get(nodeId)?.inspection?.analyses ?? []
      // An inspection that overlapped a completed analysis may predate its database write.
      const returned = new Set(received.analyses.map(analysis => analysis.id))
      const alreadySaved = cached.filter(analysis => !returned.has(analysis.id) && analysis.triggerSeq <= context.prefixSeq)
        .map(analysis => ({ ...analysis, updated: analysis.fingerprint !== received.fingerprint }))
      const inspection = { ...received, analyses: [...received.analyses, ...alreadySaved] }
      this.patchInterface(task, nodeId, { inspection, error: undefined })
      if (this.workspaceRequests.get(taskKey(task)) === workspaceRequest) this.patchTask(task, { workspace: inspection.workspace })
      const { fingerprint, missing, configured, workspace } = inspection
      const revision = workspace.confirmed?.revision
      if (lane.job?.context.nodeId === nodeId && (lane.job.fingerprint !== fingerprint || lane.job.revision !== revision || !configured || !missing.length)) {
        this.stopAnalysis()
        if (configured && revision && missing.length) lane.pending.add(nodeId)
        return
      }
      if (lane.job?.context.nodeId === nodeId || inspection.cached || !missing.length || !configured || !revision) return
      const token = JSON.stringify([fingerprint, revision])
      if (this.completed.get(attemptKey) === token) return
      const failed = this.attempts.get(attemptKey)
      if (failed?.token === token) { this.patchInterface(task, nodeId, { error: failed.error }); return }
      // Check eligibility before cancelling anything. A newer selection may have arrived during inspection.
      if (lane.job) {
        lane.pending.add(nodeId)
        if (lane.priority === nodeId) {
          lane.pending.add(lane.job.context.nodeId)
          this.stopAnalysis()
        }
        return
      }
      if (lane.priority && lane.pending.has(lane.priority) && lane.priority !== nodeId) {
        lane.pending.add(nodeId)
        return
      }
      const job = { context, requestId: crypto.randomUUID(), fingerprint, revision }
      lane.job = job
      this.patchInterface(task, nodeId, { running: true })
      void this.analyze(task, lane, job, attemptKey, token)
    } catch (error) {
      if (!currentRun()) return
      if (prefixCurrent()) this.patchInterface(task, nodeId, { error: agentError(error) })
      else lane.pending.add(nodeId)
    } finally {
      if (currentRun()) { lane.inspecting = undefined; this.drain() }
    }
  }

  private async analyze(task: TaskKey, lane: Lane, job: Job, attemptKey: string, token: string) {
    const nodeId = job.context.nodeId
    try {
      const analysis = await this.client.analyzeInterface(job.context, job.fingerprint, job.requestId)
      if (lane.job !== job) {
        const active = this.input
        if (active && taskKey(active.task) === taskKey(task) && (active.background || active.openApi === nodeId)) {
          this.lane.pending.add(nodeId)
        }
        return
      }
      this.attempts.delete(attemptKey)
      this.completed.set(attemptKey, token)
      const existing = this.view(task).interfaces.get(nodeId)?.inspection
      if (existing) {
        const saved: Analysis = { ...analysis, updated: existing.fingerprint !== analysis.fingerprint || analysis.updated }
        this.patchInterface(task, nodeId, { inspection: { ...existing, analyses: [...existing.analyses.filter(item => item.id !== saved.id), saved] } })
      }
    } catch (error) {
      if (lane.job !== job) return
      const code = agentError(error)
      if (code !== 'stale_evidence') this.attempts.set(attemptKey, { token, error: code })
      else if (this.input && this.input.session.lastSeq > job.context.prefixSeq) lane.pending.add(nodeId)
      this.patchInterface(task, nodeId, { error: code })
      if (code === 'workspace_required') void this.refreshWorkspace(task)
      if (code === 'not_configured') void this.refreshStatus()
    } finally {
      if (lane.job === job) {
        lane.job = undefined
        this.patchInterface(task, nodeId, { running: false })
        this.drain()
      }
      if (this.retiring.delete(job)) this.drain()
    }
  }

  private stopAnalysis() {
    const job = this.lane.job
    if (!job) return
    this.lane.job = undefined
    this.retiring.add(job)
    this.patchInterface(job.context, job.context.nodeId, { running: false })
    void this.client.cancelAgentRequest(job.context, job.requestId).catch(() => {})
  }

  retryAnalysis(task: TaskKey, nodeId: string) {
    if (!this.input || taskKey(task) !== taskKey(this.input.task)) return
    this.attempts.delete(JSON.stringify([task.storeId, task.sessionId, nodeId]))
    this.prioritize(task, nodeId)
  }

  private async refreshStatus() {
    const request = ++this.statusRequest
    try {
      const provider = await this.client.status()
      if (request === this.statusRequest) { this.provider = provider; this.providerError = null; this.changed() }
    } catch (error) {
      if (request === this.statusRequest) { this.provider = null; this.providerError = agentError(error); this.changed() }
    }
  }

  async modelSaved(provider: ProviderStatus) {
    this.authorizationChanges++
    this.provider = provider
    this.providerError = null
    this.changed()
    for (const key of this.workspaceRequests.keys()) this.workspaceRequests.set(key, ++this.nextWorkspaceRequest)
    for (const [key, task] of this.tasks) {
      this.tasks.set(key, { ...task, workspace: task.workspace && { ...task.workspace, confirmed: null }, confirming: false })
    }
    this.restartChecks()
    const task = this.input?.task
    try { await Promise.all([this.refreshStatus(), task && this.refreshWorkspace(task)]) }
    finally { this.authorizationChanges--; this.drain() }
  }

  async refreshWorkspace(task: TaskKey, clearError = true) {
    const key = taskKey(task)
    if (this.view(task).confirming) return
    const request = ++this.nextWorkspaceRequest
    this.workspaceRequests.set(key, request)
    try {
      const workspace = await this.client.workspace(task)
      if (this.workspaceRequests.get(key) !== request) return
      const oldRevision = this.view(task).workspace?.confirmed?.revision
      this.patchTask(task, { workspace, ...(clearError && { workspaceError: undefined }) })
      if (this.input && taskKey(this.input.task) === key && oldRevision !== workspace.confirmed?.revision &&
        (oldRevision !== undefined || !this.lane.inspecting)) this.restartChecks()
    } catch (error) {
      if (this.workspaceRequests.get(key) === request) this.patchTask(task, { workspaceError: agentError(error) })
    }
  }

  async confirmWorkspace(task: TaskKey, root: string, candidateSeq: number | null) {
    const key = taskKey(task)
    if (this.view(task).confirming) return
    const request = ++this.nextWorkspaceRequest
    this.workspaceRequests.set(key, request)
    this.patchTask(task, { confirming: true, workspaceError: undefined })
    try {
      const workspace = await this.client.confirmWorkspace(task, root, candidateSeq)
      if (this.workspaceRequests.get(key) !== request) return
      this.patchTask(task, { workspace, confirming: false })
      const active = this.input
      if (active && taskKey(active.task) === key) {
        if ((active.session.workspaceCandidate?.seq ?? 0) > (workspace.candidate?.seq ?? 0)) void this.refreshWorkspace(task)
        this.restartChecks()
      }
    } catch (error) {
      if (this.workspaceRequests.get(key) !== request) return
      this.patchTask(task, { confirming: false, workspaceError: agentError(error) })
      if (candidateSeq !== null) void this.refreshWorkspace(task, false)
      this.drain()
    }
  }

  async loadTurns(task: TaskKey) {
    try {
      const server = await this.client.listAgentTurns(task)
      const turns = new Map(this.view(task).turns.map(turn => [turn.requestId, turn]))
      for (const turn of server) {
        if (taskKey(turn.context) !== taskKey(task)) continue
        const current = turns.get(turn.requestId)
        if (current?.status !== 'running' && turn.status === 'running' && current) continue
        turns.set(turn.requestId, turn)
      }
      this.patchTask(task, { turns: [...turns.values()], turnsError: undefined })
    } catch (error) {
      this.patchTask(task, { turnsError: agentError(error) })
    }
  }

  sendNode(input = this.input): string | null {
    if (!input) return null
    for (const id of [input.selectedNode, input.drawerNode]) {
      if (id && input.session.nodes.has(id) && input.session.nodes.get(id)?.kind !== 'group') return id
    }
    return null
  }

  canRetry(task: TaskKey, nodeId: string) {
    const input = this.input
    return Boolean(input?.ready && taskKey(input.task) === taskKey(task) &&
      input.session.nodes.has(nodeId) && input.session.nodes.get(nodeId)?.kind !== 'group')
  }

  sendMessage(task: TaskKey, value: string, node = this.sendNode()): boolean {
    if (!node || !this.canRetry(task, node) || !this.input || this.view(task).turns.some(item => item.status === 'running')) return false
    const message = value.trim()
    if (!message || Array.from(message).length > 2000) return false
    const context = { ...task, nodeId: node, prefixSeq: this.input.session.lastSeq }
    const turn: Turn = { context, requestId: crypto.randomUUID(), user: message, status: 'running', answer: null, references: [], error: null }
    this.saveTurn(task, turn)
    void this.sendTurn(task, turn)
    return true
  }

  private saveTurn(task: TaskKey, turn: Turn) {
    const turns = new Map(this.view(task).turns.map(item => [item.requestId, item]))
    turns.set(turn.requestId, turn)
    this.patchTask(task, { turns: [...turns.values()] })
  }

  private async sendTurn(task: TaskKey, turn: Turn) {
    try {
      const result = await this.client.sendAgentTurn(turn.context, turn.requestId, turn.user)
      if (result.requestId !== turn.requestId || taskKey(result.context) !== taskKey(task)) throw 'invalid_context'
      this.saveTurn(task, result)
      if (result.error === 'workspace_required') void this.refreshWorkspace(task)
      if (result.error === 'not_configured') void this.refreshStatus()
    } catch (error) {
      const code = agentError(error)
      this.saveTurn(task, { ...turn, status: code === 'cancelled' ? 'cancelled' : 'failed', error: code })
      if (code === 'workspace_required') void this.refreshWorkspace(task)
      if (code === 'not_configured') void this.refreshStatus()
    }
  }

  async cancelTurn(turn: Turn) {
    try { await this.client.cancelAgentRequest(turn.context, turn.requestId) }
    catch (error) { this.patchTask(turn.context, { turnsError: agentError(error) }) }
  }
}

export function useInsightAgent(client: InsightAgentClient, state: WorkspaceState, snapshot: Snapshot | null, visible: boolean, scope: InspectionScope) {
  const [, render] = useState(0)
  const controller = useMemo(() => new InsightAgent(client, () => render(value => value + 1)), [client])
  const events = useMemo(() => state.scenario.events.slice(0, state.appliedCount), [state.scenario.events, state.appliedCount])
  const session = useMemo(() => projectSession(events, events.length), [events])
  const input = getInsightInput(state, snapshot, visible, scope, events, session)
  useLayoutEffect(() => { controller.update(input) })
  useLayoutEffect(() => () => controller.update(null), [controller])
  return { controller, input, events, session }
}

export type InsightAgentView = ReturnType<typeof useInsightAgent>
