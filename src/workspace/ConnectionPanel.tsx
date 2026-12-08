import { useEffect, useState } from 'react'
import { codexMcpConfig, connectionCheck, connectionStatus, type ConnectionCheck, type ConnectionStatus } from './connection'

type ConnectionClient = { status: typeof connectionStatus; check: typeof connectionCheck }
const defaultClient: ConnectionClient = { status: connectionStatus, check: connectionCheck }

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
  return <section className="connection-panel" aria-label="连接帮助">
    <header className="connection-heading"><h2>连接 Agent</h2><span className={`gateway-status ${status?.gateway.status === 'ready' ? 'ready' : ''}`}><i aria-hidden="true" />{!status ? '网关检测中' : status.gateway.status === 'ready' ? '本地网关可用' : `本地网关不可用（${status.gateway.message}）`}</span></header>
    <p className="connection-subtitle"><strong>本机路径</strong><span>本地网关与连接程序的路径位置。</span></p>
    {!status ? <p>正在检测连接程序</p> : config ? <><p>将配置粘贴到 config.toml，然后重启 Codex CLI。</p><pre>{config}</pre></> : <p>连接程序未随本版本安装或路径不可用。</p>}
    <div className="connection-actions"><button className="connection-primary" onClick={copy} disabled={!config}><span aria-hidden="true">▣</span> 复制配置</button><button className="connection-secondary" onClick={runCheck} disabled={busy}><span aria-hidden="true">▶</span> {busy ? '检查中…' : '本机自检'}</button></div>
    {check && <div className="connection-result"><p role="status">{check.status === 'passed' ? '本机自检通过。' : '本机自检未通过。'}仅检查本地状态，并未证明 Agent 或 AI 已接入。</p><ul>{check.checks.map(item => <li key={item.name}>{item.name === 'producer' ? '连接程序' : '本地网关'}：{item.status === 'passed' ? '通过' : '未通过'}</li>)}</ul></div>}
    {message && <p role="status" className="connection-message">{message}</p>}
    <details><summary>上报说明</summary><p>连接后使用 trace_workspace 上报任务工作区根目录。按实际进度使用 trace_task_start、trace_intent、trace_api、trace_file、trace_call、trace_done 和 trace_task_done 上报。</p><p>queued 表示已排队，committed 表示已提交；任务结束仍需明确上报。上报内容由 Agent 提供。</p></details>
    <details><summary>本机路径</summary>{status ? <><p>数据位置：{status.data_path}</p><p>程序：{status.producer_path ?? '不可用'}</p></> : <p>正在检测本机路径。</p>}</details>
  </section>
}
