import { useState } from 'react'
import { createRoot } from 'react-dom/client'
import { scenarios } from '../src/demo/scenarios'
import { projectSession } from '../src/domain/project'
import { InsightDrawer } from '../src/workspace/InsightDrawer'
import type { SemanticClient, SemanticContext, SemanticEvidence } from '../src/workspace/semantic'
function Harness() {
  const [count, setCount] = useState(3)
  const [node, setNode] = useState('login-api')
  const [result, setResult] = useState('')
  return <>{[3, 5, 6, 7].map(n => <button key={n} onClick={() => setCount(n)}>prefix {n}</button>)}<button onClick={() => setNode('login-api')}>login</button><button onClick={() => setNode('handler')}>handler node</button><button onClick={() => setNode('missing')}>invalid node</button><output>{result}</output><InsightDrawer source="demo" openSeq={1} session={projectSession(scenarios[0].events, count)} nodeId={node} onClose={() => setResult('close')} onLocateNode={id => setResult(`locate:${id}`)} onRevealEvidence={ref => setResult(`reveal:${ref.kind}:${ref.id}`)} /></>
}

const excerpt: SemanticEvidence = {
  kind: 'src', id: 'auth:3', node_id: 'login-api', seq: 3, text: 'const user = await findUser(email)\nreturn user',
  location: { path: 'src/auth/login.ts', start_line: 12, end_line: 13 },
}
let prepared: SemanticContext
const client: SemanticClient = {
  status: async () => ({ configured: true, provider: 'fixture', model: 'test', endpoint_origin: 'https://example.invalid' }),
  prepare: async (context, workspace, question) => {
    if (workspace !== 'C:\\work\\repo' || question !== '接口如何返回用户？') throw 'invalid_context'
    prepared = context
    return { ticket_id: 'ticket', context, provider: 'fixture', model: 'test', prompt_version: '2',
      event_count: 1, evidence_count: 1, byte_count: 128, events: [], evidence: [excerpt], question, expires_at: Date.now() / 1000 + 60 }
  },
  generate: async () => ({ context: prepared, provider: 'fixture', model: 'test', prompt_version: '2', sections: [
    { title: '返回值', text: '返回查到的用户。', citations: [{ kind: 'src', session_id: 'auth', id: excerpt.id, node_id: excerpt.node_id }], related_node_ids: [] },
  ] }),
  cancel: async () => {},
  release: async () => {},
}

function RealHarness() {
  const [count, setCount] = useState(3)
  return <>
    <button id="commit-event" onClick={() => setCount(5)}>提交事件</button>
    <InsightDrawer source="real" storeId="a" semanticClient={client} openSeq={1}
      session={projectSession(scenarios[0].events, count)} nodeId="login-api"
      onClose={() => {}} onLocateNode={() => {}} onRevealEvidence={() => {}} />
  </>
}

createRoot(document.getElementById('root')!).render(location.search === '?real' ? <RealHarness /> : <Harness />)
