import { SkillCard } from './SkillCard'
import { useEffect, useState } from 'react'
import { agentClients, agentMcpConfig, portableProducerPath, connectAgent, connectionCheck, connectionStatus, type AgentClient, type AgentConnection, type ConnectionCheck, type ConnectionStatus } from './connection'

type ConnectionClient = { status: typeof connectionStatus; check: typeof connectionCheck; connect: typeof connectAgent }
const defaultClient: ConnectionClient = { status: connectionStatus, check: connectionCheck, connect: connectAgent }
const CONNECT_ERRORS = new Map<unknown, string>([
  ['unsupported_platform', '一键连接适用于 Windows 桌面端。'],
  ['producer_unavailable', '连接程序未安装或路径不可用。'],
  ['config_unavailable', '无法读取或保存客户端配置，请检查文件权限。'],
  ['invalid_config', '现有配置格式无法读取。请在客户端检查配置文件后重试。'],
  ['server_conflict', '已有不同的 mindtrail 配置。请在客户端核对该条目后重试。'],
  ['config_changed', '客户端配置刚刚发生了变化，请重试。'],
  ['config_recovery', '无法恢复原配置文件名。原配置保存在客户端配置目录的 .mindtrail-mcp-*.bak 文件中。'],
])
const REPORT_EVENTS = [
  { name: 'trace_task_start', key: false },
  { name: 'trace_workspace', key: true },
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
  const [target, setTarget] = useState<AgentClient>('codex')
  const [connection, setConnection] = useState<AgentConnection | null>(null)
  const [oldPath, setOldPath] = useState<string | null>(null)
  const [message, setMessage] = useState('')
  const [busy, setBusy] = useState<'check' | 'connect' | null>(null)
  useEffect(() => {
    let live = true
    void client.status().then(value => { if (live) setStatus(value) }, () => { if (live) setMessage('无法获取连接状态。') })
    return () => { live = false }
  }, [client])
  let config: string | null = null
  try { if (status?.producer_available && status.producer_path) config = agentMcpConfig(target, status.producer_path) } catch { config = null }
  const connect = async (migrateFrom?: string) => {
    setOldPath(null)
    setBusy('connect')
    setMessage('')
    setConnection(null)
    try { setConnection(await client.connect(target, migrateFrom)) }
    catch (error) {
      if (error && typeof error === 'object' && 'migration_required' in error && typeof error.migration_required === 'string') {
        setOldPath(error.migration_required)
        return
      }
      setMessage(CONNECT_ERRORS.get(error) ?? '一键连接未完成，请重试。')
    }
    finally { setBusy(null) }
  }
  const copy = async () => {
    if (!config) return
    try { await navigator.clipboard.writeText(config); setMessage('配置已复制。') } catch { setMessage('复制失败，请手动选择配置文本。') }
  }
  const runCheck = async () => {
    setBusy('check'); setMessage('')
    try { setCheck(await client.check()) } catch { setCheck(null); setMessage('本机自检无法完成。') } finally { setBusy(null) }
  }
  const gatewayReady = status?.gateway.status === 'ready'
  return <div className="b-conn-grid">
    <section className="card" aria-label="连接帮助">
      <div className="card-h">
        <div>
          <span className="eyebrow">MCP</span>
          <h2>连接 Agent</h2>
        </div>
        <span className={`pill ${!status ? '' : gatewayReady ? 'ok' : 'err'}`}>
          <i className={`dot ${!status ? '' : gatewayReady ? 'done' : 'err'}`} aria-hidden="true" />
          {!status ? '网关检测中' : status.gateway.status === 'ready' ? '本地网关可用' : `本地网关不可用（${status.gateway.message}）`}
        </span>
      </div>
      <div className="b-conn-left">
        <label className="b-agent-select">
          <span>客户端</span>
          <select value={target} disabled={busy === 'connect'} onChange={event => {
            setOldPath(null)
            setTarget(event.target.value as AgentClient)
            setConnection(null)
            setMessage('')
          }}>
            {Object.entries(agentClients).map(([id, item]) => <option key={id} value={id}>{item.name}</option>)}
          </select>
        </label>
        {!oldPath && <div className="b-acts">
          <button className="btn primary" type="button" onClick={() => connect()} disabled={!config || busy !== null}>{busy === 'connect' ? '配置中…' : '连接并打开'}</button>
          <button className="btn" type="button" onClick={copy} disabled={!config || busy === 'connect'}>复制配置</button>
          <button className="btn" type="button" onClick={runCheck} disabled={busy !== null}>{busy === 'check' ? '检查中…' : '本机自检'}</button>
        </div>}
        {oldPath && <div className="b-agent-result b-path-choice" role="group" aria-label="选择 MindTrail 连接路径">
          <strong>{agentClients[target].name} 已配置其他目录的 MindTrail</strong>
          <p>原路径 <code>{oldPath}</code></p>
          <p>新路径 <code>{status?.producer_path && portableProducerPath(status.producer_path)}</code></p>
          <div className="b-path-options">
            <button className="btn primary" type="button" aria-describedby="mt-update-path" disabled={busy !== null} onClick={() => connect(oldPath)}>更新路径并打开</button>
            <span id="mt-update-path">将 MCP 路径切换到当前版本，并尝试打开客户端。</span>
            <button className="btn" type="button" aria-describedby="mt-keep-path" onClick={() => {
              setOldPath(null)
              setMessage('已保留原配置，未启动客户端。')
            }}>保留原配置</button>
            <span id="mt-keep-path">继续使用原路径，关闭提示，不启动客户端。</span>
          </div>
        </div>}
        {message && <span className="msg" role="status">{message}</span>}
        {connection && <div className="b-agent-result" role="status">
          <p>{connection.path_updated ? 'MCP 路径已更新到当前版本。' : connection.already_configured ? '配置已存在。' : '配置已写入。'}{connection.launch_requested ? '已请求打开客户端。' : '请手动打开客户端。'}</p>
          <code>{connection.config_path}</code>
          <p>{agentClients[target].check}</p>
        </div>}
        {!status ? <p className="fallback">正在检测连接程序。</p>
          : config ? <details>
            <summary>查看手动配置</summary>
            <p className="card-sub">{target === 'deepseek_harness'
              ? '在 DSH_HOME（默认为 ~/.dsh）下的 cordis.patch.yml 顶层追加此补丁，保留已有配置。'
              : '将 mindtrail 条目合并到客户端的 MCP 配置。'}</p>
            <pre className="code">{config}</pre>
          </details>
          : <p className="fallback">连接程序未随本版本安装或路径不可用。</p>}

        {check ? <div className="checks">
          <div className="checks-h"><strong>{check.status === 'passed' ? '本机自检通过。' : '本机自检未通过。'}</strong><span>仅检查本地状态，并未证明 Agent 或 AI 已接入。</span></div>
          {check.checks.map(item => <div className="check-row" key={item.name}>
            <span className={`pill ${item.status === 'passed' ? 'ok' : 'err'}`}>{item.status === 'passed' ? '通过' : '未通过'}</span>
            <span>{item.name === 'producer' ? '连接程序' : '本地网关'}</span>
          </div>)}
        </div> : <p className="muted">尚未运行本机自检。点击「本机自检」检查本地网关与连接程序。</p>}
        <details>
          <summary>本地路径与上报说明</summary>
          <dl className="kv">
            <div><dt>数据位置</dt><dd>{status ? status.data_path : '正在检测本机路径。'}</dd></div>
            <div><dt>连接程序</dt><dd>{status ? status.producer_path ?? '不可用' : '正在检测本机路径。'}</dd></div>
          </dl>
          <div>
            <span className="eyebrow">上报说明</span>
            <p className="card-sub">请让 Agent 开始任务后上报项目根目录，并按实际进度调用工具。</p>
            <div className="chips">
              {REPORT_EVENTS.map(item => <span className={`chip${item.key ? ' key' : ''}`} key={item.name}>{item.name}</span>)}
            </div>
            <div className="legend">
              <span className="pill run">queued 已排队</span>
              <span className="pill ok">committed 已提交</span>
              <span className="card-sub">任务结束仍需明确上报。上报内容由 Agent 提供。</span>
            </div>
          </div>
        </details>
      </div>
    </section>
    <SkillCard key={target} target={target} />
  </div>
}
