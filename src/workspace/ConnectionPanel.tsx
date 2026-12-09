import { useEffect, useState } from 'react'
import { codexMcpConfig, connectionCheck, connectionStatus, type ConnectionCheck, type ConnectionStatus } from './connection'

type ConnectionClient = { status: typeof connectionStatus; check: typeof connectionCheck }
const defaultClient: ConnectionClient = { status: connectionStatus, check: connectionCheck }
const REPORT_EVENTS = [
  { name: 'trace_workspace', key: true },
  { name: 'trace_task_start', key: false },
  { name: 'trace_intent', key: false },
  { name: 'trace_api', key: false },
  { name: 'trace_file', key: false },
  { name: 'trace_call', key: false },
  { name: 'trace_done', key: false },
  { name: 'trace_task_done', key: true },
]

export function ConnectionPanel({ client = defaultClient }: { client?: ConnectionClient }) {
  const [status, setStatus] = useState<ConnectionStatus | null>(null)
  const [check, setCheck] = useState<ConnectionCheck | null>(null)
  const [message, setMessage] = useState('')
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    let live = true
    void client.status().then(value => { if (live) setStatus(value) }, () => { if (live) setMessage('无法获取连接状态。') })
    return () => { live = false }
  }, [client])
  let config: string | null = null
  try { if (status?.producer_available && status.producer_path) config = codexMcpConfig(status.producer_path, 'codex') } catch { config = null }
  const copy = async () => {
    if (!config) return
    try { await navigator.clipboard.writeText(config); setMessage('配置已复制。') } catch { setMessage('复制失败，请手动选择配置文本。') }
  }
  const runCheck = async () => {
    setBusy(true); setMessage('')
    try { setCheck(await client.check()) } catch { setCheck(null); setMessage('本机自检无法完成。') } finally { setBusy(false) }
  }
  const gatewayReady = status?.gateway.status === 'ready'
  return <section className="card" aria-label="连接帮助">
    <div className="card-h">
      <div>
        <span className="eyebrow">MCP · codex</span>
        <h2>连接 Agent</h2>
      </div>
      <span className={`pill ${!status ? '' : gatewayReady ? 'ok' : 'err'}`}>
        <i className={`dot ${!status ? '' : gatewayReady ? 'done' : 'err'}`} aria-hidden="true" />
        {!status ? '网关检测中' : status.gateway.status === 'ready' ? '本地网关可用' : `本地网关不可用（${status.gateway.message}）`}
      </span>
    </div>
    <div className="b-conn-grid">
      <div className="b-conn-left">
        <ol className="b-steps">
          <li><span className="num">1</span><div className="step"><strong>复制配置</strong><p>粘贴到 config.toml，然后重启 Codex CLI。</p></div></li>
          <li><span className="num">2</span><div className="step"><strong>本机自检</strong><p>仅检查本地状态，并未证明 Agent 或 AI 已接入。</p></div></li>
        </ol>
        {!status ? <p className="fallback">正在检测连接程序。</p>
          : config ? <pre className="code">{config}</pre>
          : <p className="fallback">连接程序未随本版本安装或路径不可用。</p>}
        <div className="b-acts">
          <button className="btn primary" type="button" onClick={copy} disabled={!config}><span aria-hidden="true">▣</span> 复制配置</button>
          <button className="btn" type="button" onClick={runCheck} disabled={busy}><span aria-hidden="true">▶</span> {busy ? '检查中…' : '本机自检'}</button>
          {message && <span className="msg" role="status">{message}</span>}
        </div>
      </div>
      <div className="b-conn-right">
        {check ? <div className="checks">
          <div className="checks-h"><strong>{check.status === 'passed' ? '本机自检通过。' : '本机自检未通过。'}</strong><span>仅检查本地状态，并未证明 Agent 或 AI 已接入。</span></div>
          {check.checks.map(item => <div className="check-row" key={item.name}>
            <span className={`pill ${item.status === 'passed' ? 'ok' : 'err'}`}>{item.status === 'passed' ? '通过' : '未通过'}</span>
            <span>{item.name === 'producer' ? '连接程序' : '本地网关'}</span>
          </div>)}
        </div> : <p className="muted">尚未运行本机自检。点击「本机自检」检查本地网关与连接程序。</p>}
        <dl className="kv">
          <div><dt>数据位置</dt><dd>{status ? status.data_path : '正在检测本机路径。'}</dd></div>
          <div><dt>连接程序</dt><dd>{status ? status.producer_path ?? '不可用' : '正在检测本机路径。'}</dd></div>
        </dl>
        <div>
          <span className="eyebrow">上报说明</span>
          <p className="card-sub">连接后先上报任务工作区根目录，再按实际进度上报：</p>
          <div className="chips">
            {REPORT_EVENTS.map(item => <span className={`chip${item.key ? ' key' : ''}`} key={item.name}>{item.name}</span>)}
          </div>
          <div className="legend">
            <span className="pill run">queued 已排队</span>
            <span className="pill ok">committed 已提交</span>
            <span className="card-sub">任务结束仍需明确上报。上报内容由 Agent 提供。</span>
          </div>
        </div>
      </div>
    </div>
  </section>
}
