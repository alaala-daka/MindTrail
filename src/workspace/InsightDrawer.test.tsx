import { expect, it } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import { scenarios } from '../demo/scenarios'
import { projectSession } from '../domain/project'
import { InsightDrawer } from './InsightDrawer'
import { FactDrawer } from './FactDrawer'

it('keeps the original API signature accessible behind the compact heading', () => {
  const projection = projectSession(scenarios[0].events, 11)
  const session = { ...projection, nodes: new Map(projection.nodes) }
  const node = session.nodes.get('login-api')!
  const title = 'fn replace_rejected_mcp(session: String, payload: VeryLongTypeName) -> bool'
  session.nodes.set(node.id, { ...node, title })
  const drawer = renderToStaticMarkup(<InsightDrawer session={session} nodeId={node.id} source="real"
    openSeq={1} onClose={() => {}} onLocateNode={() => {}} onRevealEvidence={() => {}} />)
  expect(drawer).toContain('fn replace_rejected_mcp(…)')
  expect(drawer).toContain('payload: VeryLongTypeName) -&gt; bool</code>')
  const facts = renderToStaticMarkup(<FactDrawer session={session} source="real" selectedId={node.id}
    expanded tab="quotes" onToggle={() => {}} onTab={() => {}} onLocate={() => {}} onOpenInsight={() => {}} />)
  expect(facts).toContain('<strong title="fn replace_rejected_mcp(')
})

it('does not show demo insights or bundled evidence for colliding real identifiers', () => {
  const session = projectSession(scenarios[0].events, 11)
  const base = { session, nodeId: 'login-api', openSeq: 1, onClose() {}, onLocateNode() {}, onRevealEvidence() {} }
  const real = renderToStaticMarkup(<InsightDrawer {...base} source="real" storeId="store" events={scenarios[0].events.slice(0, 11)} />)
  const demo = renderToStaticMarkup(<InsightDrawer {...base} source="demo" events={scenarios[0].events.slice(0, 11)} />)
  expect(real).toContain('事实清单')
  expect(real).toContain('role="tab" aria-selected="true"')
  expect(real).toContain('data-event-seq="3"')
  expect(real).not.toContain('样例解读')
  expect(demo).toContain('样例解读')
  expect(demo).toContain('实时接收')
  expect(demo).toContain('src/auth/login.ts:42–43')
  expect(demo).not.toContain('aria-label="源码引用"')
  const facts = renderToStaticMarkup(<FactDrawer session={session} source="real" selectedId="login-api" expanded tab="diff" onToggle={() => {}} onTab={() => {}} onLocate={() => {}} onOpenInsight={() => {}} />)
  expect(facts).not.toContain('随包材料')
})
