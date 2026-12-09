import { useEffect, useReducer, useRef, useState } from 'react'
import { scenarios } from './demo/scenarios'
import { createWorkspace, type WorkspaceAction } from './workspace/state'
import { appReducer } from './workspace/appState'
import { Workbench } from './workspace/Workbench'
import './workspace/workbench.css'
import { desktopClient, GatewaySync, isTauri, type GatewayClient } from './workspace/gateway'
import { ConnectionPanel } from './workspace/ConnectionPanel'
import { HomeStatus } from './workspace/HomeStatus'
import { HomeTasks } from './workspace/HomeTasks'
import { WindowControls } from './workspace/WindowControls'
import { insightAgentClient, type InsightAgentClient } from './workspace/agentClient'
import { inspectionScopePreference, useInsightAgent, type InspectionScope } from './workspace/useInsightAgent'
import logo from '../src-tauri/icons/128x128.png'
export default function App({ client = desktopClient, agentClient = insightAgentClient, desktopOverride }: { client?: GatewayClient; agentClient?: InsightAgentClient; desktopOverride?: boolean } = {}) {
  const desktop = desktopOverride ?? isTauri()
  const [welcome, setWelcome] = useState(desktop)
  const [app, send] = useReducer(appReducer, { workspace: createWorkspace(scenarios[0]), snapshot: null })
  const { workspace: state, snapshot } = app
  const [scope, setScope] = useState<InspectionScope>(() => {
    try { return window.localStorage.getItem(inspectionScopePreference) === 'background' ? 'background' : 'interface' }
    catch { return 'interface' }
  })
  const insight = useInsightAgent(agentClient, state, snapshot, desktop && !welcome, scope)
  const changeScope = (next: InspectionScope) => {
    setScope(next)
    try { window.localStorage.setItem(inspectionScopePreference, next) } catch { /* still applies for this run */ }
  }
  const dispatch = (action: WorkspaceAction) => send({ type: 'workspace', action })
  const sync = useRef<GatewaySync | null>(null)
  useEffect(() => {
    if (!desktop) return
    const instance = new GatewaySync(client, snapshot => send({ type: 'snapshot', snapshot })); sync.current = instance
    const focus = () => instance.refresh()
    window.addEventListener('focus', focus); void instance.start()
    return () => { window.removeEventListener('focus', focus); instance.stop(); sync.current = null }
  }, [desktop, client])
  const { playing, runId, appliedCount } = state
  useEffect(() => {
    if (!playing) return
    const timer = window.setTimeout(() => dispatch({ type: 'tick', runId, expectedCount: appliedCount }), 1000)
    return () => window.clearTimeout(timer)
  }, [playing, runId, appliedCount])
  if (welcome) return <main className="app connection-home">
    <aside className="b-side">
      <div className="b-brand" data-tauri-drag-region="deep"><img src={logo} alt="" /><h1>MindTrail</h1></div>
      <HomeStatus />
      <div className="b-box b-demo">
        <span className="eyebrow">演示</span>
        <p>不连接 Agent，直接查看内置演示任务。</p>
        <button className="btn block" type="button" onClick={() => { sync.current?.select(null); dispatch({ type: 'switchTask', scenario: scenarios[0] }); setWelcome(false) }}>打开演示</button>
      </div>
    </aside>
    <div className="b-main-wrap">
      <header className="b-strip" data-tauri-drag-region="deep"><WindowControls /></header>
      <div className="b-main">
        <HomeTasks key={snapshot?.storeId} sessions={snapshot?.sessions ?? []}
          onOpen={session => { sync.current?.select(session); setWelcome(false) }}
          onDelete={client.deleteSessions && snapshot?.storeId ? async sessions => {
            if (!sync.current) throw new Error('gateway_unavailable')
            await sync.current.deleteSessions(snapshot.storeId!, sessions)
          } : undefined} />
        <ConnectionPanel />
      </div>
    </div>
  </main>
  return <Workbench state={state} dispatch={dispatch} snapshot={snapshot} selectReal={session => sync.current?.select(session)}
    onHome={desktop ? () => setWelcome(true) : undefined} insight={insight} scope={scope} onScopeChange={changeScope} desktop={desktop} />
}
