import { useEffect, useReducer, useRef, useState } from 'react'
import { scenarios } from './demo/scenarios'
import { createWorkspace, type WorkspaceAction } from './workspace/state'
import { appReducer } from './workspace/appState'
import { Workbench } from './workspace/Workbench'
import './workspace/workbench.css'
import { desktopClient, GatewaySync, isTauri, type GatewayClient } from './workspace/gateway'
import { ConnectionPanel } from './workspace/ConnectionPanel'
import logo from '../src-tauri/icons/128x128.png'
export default function App({ client = desktopClient, desktopOverride }: { client?: GatewayClient; desktopOverride?: boolean } = {}) {
  const desktop = desktopOverride ?? isTauri()
  const [welcome, setWelcome] = useState(desktop)
  const [app, send] = useReducer(appReducer, { workspace: createWorkspace(scenarios[0]), snapshot: null })
  const { workspace: state, snapshot } = app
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
    <header className="home-brand"><img src={logo} alt="" /><h1>MindTrail</h1></header>
    <div className="home-columns">
      <section className="home-tasks" aria-label="真实任务">
        <div className="home-tasks-heading"><h2>真实任务</h2><span aria-hidden="true" /></div>
        <div className="home-task-list">{snapshot?.sessions.length ? snapshot.sessions.map(item => <button className="home-task" key={item.session} onClick={() => { sync.current?.select(item.session); setWelcome(false) }}><span className="home-task-icon" aria-hidden="true">●</span><span>{item.title}</span><span className="home-chevron" aria-hidden="true">›</span></button>) : <p className="home-empty">暂无真实任务</p>}</div>
        <button className="home-demo" onClick={() => { sync.current?.select(null); dispatch({ type: 'switchTask', scenario: scenarios[0] }); setWelcome(false) }}>打开演示</button>
      </section>
      <ConnectionPanel />
    </div>
  </main>
  return <Workbench state={state} dispatch={dispatch} snapshot={snapshot} selectReal={session => sync.current?.select(session)} onHome={desktop ? () => setWelcome(true) : undefined} />
}
