import { useConnectionStatus } from './useConnectionStatus'

export function HomeStatus() {
  const { status, failed } = useConnectionStatus()
  const pending = failed ? '无法获取状态' : '检测中'
  return <div className="b-box">
    <span className="eyebrow">本机状态</span>
    <div className="b-stat">
      <i className={`dot ${status ? (status.gateway.status === 'ready' ? 'done' : 'err') : ''}`} aria-hidden="true" />
      <div>
        <strong>本地网关</strong>
        <span>{!status ? pending : status.gateway.status === 'ready' ? '可用' : `不可用（${status.gateway.message}）`}</span>
      </div>
    </div>
    <div className="b-stat">
      <i className={`dot ${status ? (status.producer_available ? 'done' : 'err') : ''}`} aria-hidden="true" />
      <div>
        <strong>连接程序</strong>
        <span>{!status ? pending : status.producer_available ? '已安装' : '不可用'}</span>
      </div>
    </div>
    <div className="b-stat">
      <i className="dot" aria-hidden="true" />
      <div>
        <strong>数据位置</strong>
        <span className="mono">{status ? status.data_path : pending}</span>
      </div>
    </div>
  </div>
}
