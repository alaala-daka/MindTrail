import { createRoot } from 'react-dom/client'
import App from '../src/App'
import { scenarios } from '../src/demo/scenarios'
import type { GatewayClient } from '../src/workspace/gateway'

const events = scenarios[0].events.map(event => ({ ...event, session: 'real-task' }))
let sessions = [
  { session: 'extra-task', title: '另一项已完成任务', project: 'synthetic', status: 'done', last_seq: 2 },
  { session: 'real-task', title: '真实合成任务', project: 'synthetic', status: 'done', last_seq: events.length },
  { session: 'running-task', title: '运行中的任务', project: 'synthetic', status: 'running', last_seq: 1 },
]
const client: GatewayClient = {
  status: async () => ({ status:'ready', store_id:'synthetic-store' }),
  sessions: async after => ({ store_id:'synthetic-store', sessions:after ? [] : sessions }),
  events: async (_session,since,limit) => ({ store_id:'synthetic-store', page:{events:events.slice(since,since+limit),last_seq:events.length,status:'done'} }),
  subscribe: async () => () => {},
  deleteSessions: async (storeId, selected) => {
    if (storeId !== 'synthetic-store') throw new Error('gateway_unavailable')
    if (sessions.some(item => selected.includes(item.session) && item.status !== 'done')) throw new Error('task_running')
    sessions = sessions.filter(item => !selected.includes(item.session))
  },
}
createRoot(document.getElementById('root')!).render(<App desktopOverride client={client} />)
