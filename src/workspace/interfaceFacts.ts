import type { TrailEvent } from '../domain/events'
import type { TaskKey } from './agentClient'

export type FactCard = { id: string; event: TrailEvent }

function reportNode(event: TrailEvent): string | null {
  if ('id' in event.payload) return event.payload.id
  if (event.type === 'task.start' || event.type === 'task.done' || event.type === 'task.workspace') return 'root'
  return null
}

function eventTime(ts: string) {
  const match = /^(\d{4}-\d\d-\d\d[Tt]\d\d:\d\d:)(\d\d)(?:\.(\d+))?([Zz]|[+-]\d\d:\d\d)$/.exec(ts)
  const parsed = match ? Date.parse(match[1] + (match[2] === '60' ? '59' : match[2]) + match[4]) : Date.parse(ts)
  const valid = !Number.isNaN(parsed)
  return {
    valid,
    second: valid ? parsed : 0,
    leap: match && match[2] === '60' ? 1 : 0,
    fraction: match ? (match[3] ?? '').replace(/0+$/, '') : '',
  }
}

export function interfaceFacts(events: readonly TrailEvent[], nodeId: string, task: TaskKey): FactCard[] {
  const committed = new Map<number, TrailEvent>()
  for (const event of events) {
    if (event.session === task.sessionId && !committed.has(event.seq)) committed.set(event.seq, event)
  }
  const rows = [...committed.values()]
  const implementation = new Set(rows.flatMap(event => event.type === 'call.edge' && event.payload.from === nodeId ? [event.payload.to] : []))
  const relevant = rows.filter(event => {
    const node = reportNode(event)
    return event.type === 'call.edge'
      ? event.payload.from === nodeId || event.payload.to === nodeId
      : node !== null && (node === nodeId || (event.type !== 'task.workspace' && implementation.has(node)))
  })
  return relevant.map(event => ({ event, time: eventTime(event.ts) }))
    .sort((a, b) => (a.time.valid === b.time.valid ? 0 : a.time.valid ? -1 : 1) ||
      a.time.second - b.time.second || a.time.leap - b.time.leap ||
      (a.time.fraction < b.time.fraction ? -1 : a.time.fraction > b.time.fraction ? 1 : 0) || a.event.seq - b.event.seq)
    .map(({ event }) => ({ id: JSON.stringify([task.storeId, task.sessionId, event.seq]), event }))
}

export function affectedInterfaces(events: readonly TrailEvent[], appended: readonly TrailEvent[], apiIds: ReadonlySet<string>): Set<string> {
  const affected = new Set<string>()
  const implementationReports = new Set<string>()
  for (const event of appended) {
    if (event.type === 'call.edge') {
      if (apiIds.has(event.payload.from)) affected.add(event.payload.from)
      if (apiIds.has(event.payload.to)) affected.add(event.payload.to)
    } else {
      const node = reportNode(event)
      if (node && event.type !== 'task.workspace') {
        implementationReports.add(node)
        if (apiIds.has(node)) affected.add(node)
      }
    }
  }
  if (implementationReports.size) {
    for (const event of events) {
      if (event.type === 'call.edge' && apiIds.has(event.payload.from) && implementationReports.has(event.payload.to)) {
        affected.add(event.payload.from)
      }
    }
  }
  return affected
}
