import { expect, it } from 'vitest'
import type { TrailEvent } from '../domain/events'
import { affectedInterfaces, interfaceFacts } from './interfaceFacts'

const event = (seq: number, ts: string, value: Pick<TrailEvent, 'type' | 'payload'>) =>
  ({ v: 1, session: 'task', seq, ts, ...value }) as TrailEvent
const api = { type: 'api.expose' as const, payload: { id: 'api', kind: 'fn' as const, signature: 'find()' } }

it('keeps committed rows, both edges, and outgoing implementation reports with stable identity', () => {
  const a = event(2, '2026-12-07T12:00:00.0001+08:00', api)
  const out = event(4, '2026-12-07T04:00:00.0002Z', { type: 'call.edge', payload: { from: 'api', to: 'impl', kind: 'calls' } })
  const again = event(5, '2026-12-07T04:00:00.00010Z', api)
  const unrelated = event(6, '2026-12-07T04:00:00Z', { ...api, payload: { ...api.payload, id: 'other' } })
  const incoming = event(7, '2026-12-07T04:00:01Z', { type: 'call.edge', payload: { from: 'caller', to: 'api', kind: 'calls' } })
  const implementation = event(8, '2026-12-07T04:00:00.00015Z', { type: 'file.change', payload: { id: 'impl', path: 'impl.ts', action: 'modify', stats: { add: 1, del: 0 } } })
  const task = { storeId: 'db', sessionId: 'task' }
  const events = [a, out, again, unrelated, incoming, again]
  const cards = interfaceFacts(events, 'api', task)
  expect(cards.map(card => card.event.seq)).toEqual([2, 5, 4, 7])
  const after = interfaceFacts([...events, implementation], 'api', task)
  expect(after.map(card => card.event.seq)).toEqual([2, 5, 8, 4, 7])
  expect(after.filter(card => card.event.seq !== 8)).toEqual(cards)
  expect(affectedInterfaces([...events, implementation], [implementation], new Set(['api', 'other']))).toEqual(new Set(['api']))
})

it('orders offset-equivalent leap seconds after the last ordinary fraction', () => {
  const task = { storeId: 'db', sessionId: 'task' }
  const events = [
    event(2, '2017-01-01T00:00:00Z', api),
    event(3, '2017-01-01T07:59:60.2+08:00', api),
    event(4, '2016-12-31T23:59:60.20Z', api),
    event(5, '2016-12-31T23:59:59.999999999Z', api),
    event(6, '2016-12-31T23:59:60.000000001Z', api),
  ]
  expect(interfaceFacts(events, 'api', task).map(card => card.event.seq)).toEqual([5, 6, 3, 4, 2])
})

it('orders unparsable timestamps after every parsable event', () => {
  const task = { storeId: 'db', sessionId: 'task' }
  const events = [
    event(2, '2026-12-07T12:00:00Z', api),
    event(3, 'not-a-timestamp', api),
    event(4, '2026-13-45T99:99:59Z', api),
    event(5, '2026-12-07T11:00:00Z', api),
  ]
  expect(interfaceFacts(events, 'api', task).map(card => card.event.seq)).toEqual([5, 2, 3, 4])
})
