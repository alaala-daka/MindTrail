import { expect, it, vi } from 'vitest'
import type { TrailEvent } from '../domain/events'
import { projectSession } from '../domain/project'
import { scenarios } from '../demo/scenarios'
import { agentErrorText, workspaceCandidate, type AgentContext, type Analysis, type InsightAgentClient, type InterfaceInspection, type TaskKey, type Turn, type WorkspaceView } from './agentClient'
import type { Snapshot } from './gateway'
import { createWorkspace } from './state'
import { getInsightInput, InsightAgent } from './useInsightAgent'

it('explains distinct model and tool failures', () => {
  expect(agentErrorText('output_truncated')).toContain('截断')
  expect(agentErrorText('invalid_tool_call')).toContain('参数')
  expect(agentErrorText('tool_limit')).toContain('上限')
  expect(agentErrorText('empty_answer')).toContain('未返回')
  expect(agentErrorText('answer_too_long')).toContain('16000')
})

const task = (sessionId = 'A', storeId = 'db'): TaskKey => ({ sessionId, storeId })
const configured = { configured: true, model: 'test', provider: 'fixture', endpoint_origin: 'https://example.invalid' }
const bound: WorkspaceView = { candidate: null, confirmed: { root: 'C:\\work', revision: 'initial-root' } }
const api = (id: string, summary?: string) => ({ id, kind: 'fn', signature: `${id}()`, ...(summary && { summary }) })
function event(session: string, seq: number, type: TrailEvent['type'], payload: TrailEvent['payload']): TrailEvent {
  return { v: 1, session, seq, type, payload, ts: '2026-12-07T04:00:00Z' } as TrailEvent
}
function input({ id = 'A', store = 'db', scope = 'interface', selected = 'one', opened = 'one', watermark = 4, done = false, events: override }:
  { id?: string; store?: string; scope?: 'background' | 'interface'; selected?: string; opened?: string | null; watermark?: number; done?: boolean; events?: TrailEvent[] } = {}) {
  const events = override ?? [
    event(id, 1, 'task.start', { title: id, project: 'test', goal: 'test' }),
    event(id, 2, 'api.expose', api('one')),
    event(id, 3, 'api.expose', api('two')),
    event(id, 4, 'call.edge', { from: 'one', to: 'impl', kind: 'calls' }),
  ]
  const state = { ...createWorkspace(scenarios[0]), identity: { kind: 'real' as const, storeId: store, session: id }, insightNodeId: opened, selectedId: selected }
  const snapshot: Snapshot = { storeId: store, selected: id, watermark, events, sessions: [], status: done ? 'done' : 'open', error: null, changedStore: false }
  return getInsightInput(state, snapshot, true, scope, events, projectSession(events, events.length))!
}
function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}
const inspection = (overrides: Partial<InterfaceInspection> = {}): InterfaceInspection =>
  ({ triggerSeq: 2, fingerprint: 'same', missing: ['purpose'], analyses: [], configured: true, workspace: bound, ...overrides })
const saved = (fingerprint: string): Analysis => ({ id: fingerprint, triggerSeq: 2, fingerprint, generatedAt: 1, text: 'result', updated: false, references: [] })
function fake() {
  let workspace = bound
  const client = {
    status: vi.fn(async () => configured),
    settings: vi.fn(async () => null),
    configure: vi.fn(async () => configured),
    workspace: vi.fn(async () => workspace),
    confirmWorkspace: vi.fn(async (_task: TaskKey, root: string) => {
      workspace = { ...workspace, confirmed: { root, revision: root } }
      return workspace
    }),
    inspectInterface: vi.fn(async (_context: AgentContext): Promise<InterfaceInspection> => inspection({ workspace })),
    analyzeInterface: vi.fn(async (_context: AgentContext, fingerprint: string, _requestId: string) => saved(fingerprint)),
    listAgentTurns: vi.fn(async (_task: TaskKey): Promise<Turn[]> => []),
    sendAgentTurn: vi.fn(async (context: AgentContext, requestId: string, user: string): Promise<Turn> => ({ context, requestId, user, status: 'done', answer: 'answer', references: [], error: null })),
    cancelAgentRequest: vi.fn(async (_context: AgentContext, _id: string) => {}),
    readAgentReference: vi.fn(async () => ({ kind: 'unavailable' as const })),
    readEventSource: vi.fn(async () => ({ kind: 'unavailable' as const })),
  } satisfies InsightAgentClient
  return { agent: new InsightAgent(client, () => {}), client }
}
async function flush() { for (let i = 0; i < 16; i++) await Promise.resolve() }

it('waits for the full committed prefix and discards a superseded inspection', async () => {
  const { agent, client } = fake()
  agent.update(input({ watermark: 6 }))
  await flush()
  expect(client.inspectInterface).not.toHaveBeenCalled()
  const earlier = deferred<InterfaceInspection>()
  // Use the later two inspections to exercise monotonically advancing evidence.
  client.inspectInterface.mockImplementation(() => earlier.promise)
  agent.update(input())
  await flush()
  const base = input().events
  agent.update(input({ events: [...base, event('A', 5, 'api.expose', api('one', 'now complete'))] }))
  client.inspectInterface.mockResolvedValue(inspection({ missing: [], fingerprint: 'filled' }))
  earlier.resolve(inspection())
  await flush()
  expect(client.inspectInterface.mock.calls.map(([context]) => context.prefixSeq)).toContain(5)
  expect(client.analyzeInterface).not.toHaveBeenCalled()
  expect(agent.view(task()).interfaces.get('one')?.inspection?.fingerprint).toBe('filled')
  agent.update(input({ events: [...base, event('A', 5, 'api.expose', api('one', 'now complete'))], done: true }))
  await flush()
  expect(client.inspectInterface.mock.lastCall?.[0].prefixSeq).toBe(5)
})

it('coalesces equivalent reports and stops a running analysis when MCP fills the evidence', async () => {
  const { agent, client } = fake()
  const run = deferred<Analysis>()
  client.analyzeInterface.mockReturnValue(run.promise)
  const initial = input()
  agent.update(initial)
  await flush()
  expect(client.analyzeInterface).toHaveBeenCalledTimes(1)
  const [started, , id] = client.analyzeInterface.mock.calls[0]
  const duplicate = [...initial.events, event('A', 5, 'api.expose', api('one'))]
  agent.update(input({ events: duplicate }))
  await flush()
  expect(client.analyzeInterface).toHaveBeenCalledTimes(1)
  expect(client.cancelAgentRequest).not.toHaveBeenCalled()
  client.inspectInterface.mockResolvedValue(inspection({ fingerprint: 'filled', triggerSeq: 6, missing: [] }))
  agent.update(input({ events: [...duplicate, event('A', 6, 'api.expose', api('one', 'filled'))] }))
  await flush()
  expect(client.cancelAgentRequest).toHaveBeenCalledWith(started, id)
  run.resolve(saved('same'))
  await flush()
  expect(agent.view(task()).interfaces.get('one')?.inspection?.analyses).toEqual([])
})

it('retains a newly committed analysis if an overlapping inspection read the older database snapshot', async () => {
  const { agent, client } = fake()
  const model = deferred<Analysis>()
  const oldSnapshot = deferred<InterfaceInspection>()
  client.analyzeInterface.mockReturnValue(model.promise)
  agent.update(input())
  await flush()
  client.inspectInterface.mockReturnValueOnce(oldSnapshot.promise)
  const base = input().events
  agent.update(input({ events: [...base, event('A', 5, 'api.expose', api('one'))] }))
  model.resolve(saved('same'))
  await flush()
  oldSnapshot.resolve(inspection())
  await flush()
  expect(agent.view(task()).interfaces.get('one')?.inspection?.analyses).toEqual([saved('same')])
  expect(client.analyzeInterface).toHaveBeenCalledTimes(1)
})

it('continues the background queue after closing the drawer and committing task completion', async () => {
  const { agent, client } = fake()
  const pending = deferred<Analysis>()
  client.analyzeInterface.mockReturnValueOnce(pending.promise)
  const started = input({ scope: 'background' })
  agent.update(started)
  await flush()
  agent.update(input({ scope: 'background', opened: null }))
  expect(client.cancelAgentRequest).not.toHaveBeenCalled()
  agent.update(input({ scope: 'background', done: true, opened: null }))
  expect(client.cancelAgentRequest).not.toHaveBeenCalled()
  pending.resolve(saved('same'))
  await flush()
  expect(client.analyzeInterface).toHaveBeenCalledTimes(1)
  client.inspectInterface.mockResolvedValue(inspection({ fingerprint: 'terminal', missing: [] }))
  agent.update(input({ scope: 'background', done: true, opened: null, events: [...started.events, event('A', 5, 'task.done', {})] }))
  await flush()
  expect(client.inspectInterface.mock.lastCall?.[0]).toEqual({ ...task(), nodeId: 'two', prefixSeq: 5 })
})

it('preempts for a selected incomplete API without a drawer and resumes the interrupted work', async () => {
  const { agent, client } = fake()
  const first = deferred<Analysis>()
  client.analyzeInterface.mockReturnValueOnce(first.promise)
  const options = { scope: 'background' as const, opened: null }
  agent.update(input(options))
  await flush()
  agent.update(input({ ...options, selected: 'two' }))
  await flush()
  expect(client.cancelAgentRequest).toHaveBeenCalledTimes(1)
  expect(client.analyzeInterface).toHaveBeenCalledTimes(1)
  first.reject('cancelled')
  await flush()
  expect(client.analyzeInterface.mock.calls.map(([ctx]) => ctx.nodeId)).toEqual(['one', 'two', 'one'])
  expect(agent.view(task()).interfaces.get('one')?.error).toBeUndefined()
})

it.each([inspection({ missing: [] }), inspection({ cached: true, analyses: [saved('same')] })])(
  'keeps background work running when the opened card needs no model call', async complete => {
    const { agent, client } = fake()
    const first = deferred<Analysis>()
    client.analyzeInterface.mockReturnValueOnce(first.promise)
    agent.update(input({ scope: 'background' }))
    await flush()
    client.inspectInterface.mockResolvedValue(complete)
    agent.update(input({ scope: 'background', opened: 'two' }))
    await flush()
    expect(client.inspectInterface.mock.lastCall?.[0].nodeId).toBe('two')
    expect(client.cancelAgentRequest).not.toHaveBeenCalled()
    first.resolve(saved('same'))
    await flush()
    expect(client.analyzeInterface).toHaveBeenCalledTimes(1)
})

it('prioritizes the opened API in background and cancels on task, scope and store transitions', async () => {
  const { agent, client } = fake()
  const first = deferred<Analysis>()
  const second = deferred<Analysis>()
  const third = deferred<Analysis>()
  client.analyzeInterface.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise).mockReturnValueOnce(third.promise)
  agent.update(input({ scope: 'background', opened: 'two' }))
  await flush()
  expect(client.analyzeInterface.mock.calls.map(([context]) => context.nodeId)).toEqual(['two'])
  agent.update(input({ id: 'B', scope: 'background' }))
  await flush()
  expect(client.cancelAgentRequest).toHaveBeenCalledWith(client.analyzeInterface.mock.calls[0][0], client.analyzeInterface.mock.calls[0][2])
  expect(client.analyzeInterface.mock.calls[1][0]).toEqual({ storeId: 'db', sessionId: 'B', nodeId: 'one', prefixSeq: 4 })
  agent.update(input({ id: 'A', scope: 'interface', opened: 'one' }))
  first.reject('cancelled')
  await flush()
  expect(client.analyzeInterface.mock.calls[2][0].sessionId).toBe('A')
  agent.update(input({ id: 'A', store: 'new', scope: 'background', opened: null }))
  await flush()
  expect(client.analyzeInterface.mock.calls[3][0].storeId).toBe('new')
  expect(client.cancelAgentRequest).toHaveBeenCalledTimes(3)
  const next = input({ id: 'A', store: 'new', scope: 'background', opened: null })
  const terminal = [...next.events, event('A', 5, 'task.done', {})]
  const before = client.inspectInterface.mock.calls.length
  agent.update(input({ id: 'A', store: 'new', scope: 'background', opened: null, events: terminal, done: true }))
  await flush()
  expect(client.inspectInterface).toHaveBeenCalledTimes(before)
  agent.update(input({ id: 'A', store: 'new', scope: 'background', opened: 'one', events: terminal, done: true }))
  await flush()
  expect(client.inspectInterface.mock.lastCall?.[0]).toEqual({ storeId: 'new', sessionId: 'A', nodeId: 'one', prefixSeq: 5 })
  second.reject('cancelled')
  third.reject('cancelled')
})

it.each(['interface', 'background'] as const)('retries an empty answer only on reopening the API in %s mode', async scope => {
  const { agent, client } = fake()
  client.analyzeInterface.mockRejectedValueOnce('empty_answer')
  const calls = () => client.analyzeInterface.mock.calls.filter(([ctx]) => ctx.nodeId === 'one')
  agent.update(input({ scope }))
  await flush()
  agent.update(input({ scope }))
  await flush()
  expect(calls()).toHaveLength(1)
  agent.update(input({ scope, opened: null }))
  await flush()
  expect(calls()).toHaveLength(1)
  agent.update(input({ scope }))
  await flush()
  expect(calls()).toHaveLength(2)
  expect(agent.view(task()).interfaces.get('one')?.error).toBeUndefined()
})

it('does not spin on failures, retries explicitly, and lets Rust revalidate saved results after rebinding', async () => {
  const { agent, client } = fake()
  client.analyzeInterface.mockRejectedValueOnce('transport')
  const initial = input()
  agent.update(initial)
  await flush()
  expect(agent.view(task()).interfaces.get('one')?.error).toBe('transport')
  agent.update(input({ events: [...initial.events, event('A', 5, 'api.expose', api('one'))] }))
  await flush()
  expect(client.analyzeInterface).toHaveBeenCalledTimes(1)
  agent.retryAnalysis(task(), 'one')
  await flush()
  expect(client.analyzeInterface).toHaveBeenCalledTimes(2)
  const row = agent.view(task()).interfaces.get('one')?.inspection?.analyses[0]
  client.inspectInterface.mockImplementation(async () => inspection({ analyses: [row!], workspace: await client.workspace() }))
  await agent.confirmWorkspace(task(), 'C:\\new', null)
  await flush()
  expect(client.analyzeInterface).toHaveBeenCalledTimes(3)
  await agent.modelSaved(configured)
  await flush()
  expect(client.status).toHaveBeenCalled()
  expect(client.workspace).toHaveBeenCalled()
  expect(client.analyzeInterface).toHaveBeenCalledTimes(3)
})

it('shows the newer committed candidate during a pending confirmation and refreshes after the obsolete attempt', async () => {
  const { agent, client } = fake()
  const confirming = deferred<WorkspaceView>()
  const first = { root: 'C:\\first', seq: 5 }
  const later = { root: 'C:\\later', seq: 6 }
  const initial = [...input().events, event('A', 5, 'task.workspace', { workspaceRoot: first.root })]
  const obsolete: WorkspaceView = { candidate: first, confirmed: null }
  client.workspace.mockResolvedValue(obsolete)
  agent.update(input({ opened: null, events: initial }))
  await flush()
  client.confirmWorkspace.mockReturnValueOnce(confirming.promise)
  const result = agent.confirmWorkspace(task(), first.root, first.seq)
  const newInput = input({ opened: null, events: [...initial, event('A', 6, 'task.workspace', { workspaceRoot: later.root })] })
  agent.update(newInput)
  expect(workspaceCandidate(agent.view(task()).workspace, newInput.session.workspaceCandidate)).toEqual(later)
  client.workspace.mockResolvedValue({ ...obsolete, candidate: later })
  confirming.reject('invalid_workspace')
  await result
  await flush()
  expect(agent.view(task()).workspace?.candidate).toEqual(later)
  expect(agent.view(task()).workspaceError).toBe('invalid_workspace')
})

it('keeps chat attached to the firing task, uses the selected real node, and preserves original retry context', async () => {
  const { agent, client } = fake()
  const pending = deferred<Turn>()
  client.sendAgentTurn.mockReturnValueOnce(pending.promise)
  agent.update(input({ selected: 'two' }))
  await flush()
  expect(agent.sendMessage(task(), 'explain')).toBe(true)
  const [context, requestId, user] = client.sendAgentTurn.mock.calls[0]
  expect(context.nodeId).toBe('two')
  agent.update(input({ id: 'B' }))
  agent.update(null)
  expect(client.cancelAgentRequest.mock.calls.some(([, id]) => id === requestId)).toBe(false)
  pending.resolve({ requestId, context, user, status: 'failed', answer: null, error: 'transport', references: [] })
  await flush()
  expect(agent.view(task('B')).turns).toHaveLength(0)
  expect(agent.view(task()).turns[0].status).toBe('failed')
  agent.update(input({ selected: 'unassigned' }))
  expect(agent.sendNode()).toBe('one')
  expect(agent.sendMessage(task(), user, context.nodeId)).toBe(true)
  await flush()
  expect(client.sendAgentTurn.mock.calls[1][0].nodeId).toBe('two')
  expect(agent.view(task()).turns[1].answer).toBe('answer')
})
