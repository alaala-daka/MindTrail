import { useEffect, useRef, useState } from 'react'
import { isTauri } from './gateway'
import { insightAgentClient, type InsightAgentClient, type ProviderStatus, type SavedSettings } from './agentClient'
import type { InspectionScope } from './useInsightAgent'

function apiProtocol(baseUrl: string) {
  try {
    const address = new URL(baseUrl.trim())
    if (address.hostname === 'api.anthropic.com' || address.pathname.replace(/\/+$/, '').endsWith('/messages')) {
      return 'Anthropic Messages'
    }
  } catch { /* An incomplete address is validated when saving. */ }
  return 'OpenAI Chat Completions'
}

export function ModelSettings({ onClose, onSaved, scope = 'interface', onScopeChange, client = insightAgentClient, desktop = isTauri() }: {
  onClose: () => void
  onSaved?: (status: ProviderStatus) => void
  scope?: InspectionScope
  onScopeChange?: (scope: InspectionScope) => void
  client?: InsightAgentClient
  desktop?: boolean
}) {
  const [baseUrl, setBaseUrl] = useState('')
  const [model, setModel] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [status, setStatus] = useState<ProviderStatus | null>(null)
  const [message, setMessage] = useState('')
  const [saving, setSaving] = useState(false)
  const [loading, setLoading] = useState(desktop)
  const [saved, setSaved] = useState<SavedSettings | null>(null)
  const close = useRef<HTMLButtonElement>(null)
  const dialog = useRef<HTMLElement>(null)
  useEffect(() => {
    close.current?.focus()
    if (desktop) void Promise.all([client.status(), client.settings()])
      .then(([current, stored]) => { setStatus(current); setSaved(stored); if (stored) { setBaseUrl(stored.base_url); setModel(stored.model) } })
      .catch(() => setMessage('无法读取已保存的模型配置，请检查 Windows 凭据管理器。'))
      .finally(() => setLoading(false))
  }, [client, desktop])
  async function save(event: React.FormEvent) {
    event.preventDefault()
    setSaving(true); setMessage('')
    try {
      const next = await client.configure(baseUrl, model, apiKey)
      setStatus(next); setSaved({ base_url: baseUrl.trim(), model: model.trim(), has_saved_key: true }); setApiKey(''); setMessage('模型配置已保存并应用。')
      onSaved?.(next)
    } catch (error) {
      const messages: Record<string, string> = {
        key_required: '请填写 API 密钥。',
        key_required_for_new_address: 'API 地址已更改，请重新填写密钥。',
        invalid_config: '配置无效，请检查 HTTPS 地址、模型名称和 API 密钥。',
        config_too_large: '配置内容过长，无法保存到 Windows 凭据管理器。',
        storage_error: '无法访问 Windows 凭据管理器，配置未保存。',
        unsupported_platform: '当前平台暂不支持保存模型配置。',
        apply_error: '配置已保存，但本次运行未能应用，请重启应用。',
      }
      setMessage(messages[String(error)] ?? '无法保存模型配置，请重试。')
    }
    finally { setSaving(false) }
  }
  return <div className="settings-overlay" onMouseDown={event => { if (event.target === event.currentTarget) onClose() }} onKeyDown={event => {
    if (event.key === 'Escape') { onClose(); return }
    if (event.key !== 'Tab') return
    const controls = [...(dialog.current?.querySelectorAll<HTMLElement>('button:enabled, input:enabled') ?? [])]
      .filter(control => !(control instanceof HTMLInputElement) || control.type !== 'radio' || control.checked)
    const first = controls[0]
    const last = controls[controls.length - 1]
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus() }
    if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus() }
  }}>
    <section ref={dialog} className="settings-dialog" role="dialog" aria-modal="true" aria-labelledby="settings-title">
      <header className="settings-header"><h2 id="settings-title">设置</h2><button ref={close} className="settings-close" aria-label="关闭设置" onClick={onClose}>×</button></header>
      <div className="settings-layout">
        <nav className="settings-nav" aria-label="设置分类"><div className="settings-nav-active"><span aria-hidden="true">◈</span> 模型</div></nav>
        <div className="settings-content">
          <div className="settings-heading"><div><h3>模型</h3><p>用于事实补充分析和任务 Agent 对话。</p></div><span className={`settings-status ${status?.configured ? 'configured' : ''}`}><i />{status?.configured ? '已配置' : '未配置'}</span></div>
          {status?.configured && <div className="settings-current"><span>当前使用</span><strong>{status.model}</strong><small>{status.endpoint_origin}</small></div>}
          {onScopeChange && <fieldset className="settings-card inspection-scope">
            <legend>自动分析检查范围</legend>
            <label><input type="radio" name="inspection-scope" checked={scope === 'interface'} onChange={() => onScopeChange('interface')} /> 当前接口</label>
            <label><input type="radio" name="inspection-scope" checked={scope === 'background'} onChange={() => onScopeChange('background')} /> 后台检查</label>
            <p>后台检查会自动补充当前真实任务中缺失的接口用途和实现位置，包括已完成的任务。优先分析你点击的接口，可能产生模型调用费用。</p>
          </fieldset>}
          <form className="settings-card" onSubmit={save}>
            <div className="settings-card-title"><div><h4>模型 API</h4><p>支持 DeepSeek、Kimi、GLM、GPT 和 Claude。</p></div><span className="settings-protocol">HTTPS</span></div>
            <label><span id="model-api-address">API 地址</span><input aria-labelledby="model-api-address" aria-describedby="model-api-address-help" value={baseUrl} onChange={event => setBaseUrl(event.target.value)} type="url" placeholder="https://api.example.com/v1" required autoComplete="url" /><small id="model-api-address-help">填写服务的 API 基础地址，须使用 HTTPS。</small></label>
            <label>API 协议<input value={apiProtocol(baseUrl)} readOnly /></label>
            <label><span id="model-name">模型名称</span><input aria-labelledby="model-name" aria-describedby="model-name-help" value={model} onChange={event => setModel(event.target.value)} placeholder="例如：模型 ID" required autoComplete="off" /><small id="model-name-help">填写服务商提供的模型 ID，并选择支持工具调用的模型。</small></label>
            <label><span id="model-key">API 密钥</span><input aria-labelledby="model-key" aria-describedby="model-key-help" value={apiKey} onChange={event => setApiKey(event.target.value)} type="password" placeholder={saved?.has_saved_key ? '已保存，留空则保留原密钥' : '输入 API 密钥'} required={!saved?.has_saved_key} autoComplete="off" /><small id="model-key-help">更改 API 地址时，请重新输入密钥。</small></label>
            <div className="settings-note">配置保存在当前 Windows 用户的凭据管理器中。保存模型配置后，请重新确认任务工作区的源码授权。</div>
            {!desktop && <p className="settings-message">浏览器预览无法配置模型，请在桌面应用中设置。</p>}
            {message && <p className="settings-message" role="status">{message}</p>}
            <div className="settings-actions"><button type="button" onClick={onClose}>取消</button><button type="submit" disabled={!desktop || saving || loading}>{saving ? '保存中…' : '保存配置'}</button></div>
          </form>
        </div>
      </div>
    </section>
  </div>
}
