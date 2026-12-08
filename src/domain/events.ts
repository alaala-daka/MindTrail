type SourceLocation = { path?: string; startLine?: number; endLine?: number }
export type TaskWorkspacePayload = { workspaceRoot: string }

export type Payloads = {
  'task.start': { title: string; goal: string; project: string }
  'task.workspace': TaskWorkspacePayload
  'capability.intent': SourceLocation & { id: string; title: string; summary?: string }
  'capability.done': SourceLocation & { id: string; summary?: string }
  'api.expose': SourceLocation & { id: string; capabilityId?: string; kind: 'http' | 'cli' | 'fn'; signature: string; summary?: string }
  'file.change': SourceLocation & { id: string; capabilityId?: string; path: string; action: 'create' | 'modify' | 'delete'; purpose?: string; stats: { add: number; del: number } }
  'call.edge': { from: string; to: string; kind: 'calls' | 'imports' }
  'task.done': { summary?: string }
}
export type TrailEvent = { [K in keyof Payloads]: { v: 1; session: string; seq: number; ts: string; type: K; payload: Payloads[K] & { quote?: string; context?: string } } }[keyof Payloads]
