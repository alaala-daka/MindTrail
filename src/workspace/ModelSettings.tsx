import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { isTauri } from './gateway'

type Status = { configured: boolean; model: string | null; endpoint_origin: string | null }
type SavedSettings = { base_url: string; model: string; has_saved_key: boolean }

export function ModelSettings({ onClose }: { onClose: () => void }) {
  const desktop = isTauri()
  const [baseUrl, setBaseUrl] = useState('')
  const [model, setModel] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [status, setStatus] = useState<Status | null>(null)
  const [message, setMessage] = useState('')
  const [saving, setSaving] = useState(false)
  const [loading, setLoading] = useState(desktop)
  const [saved, setSaved] = useState<SavedSettings | null>(null)
  const close = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    close.current?.focus()
    if (desktop) void Promise.all([invoke<Status>('semantic_status'), invoke<SavedSettings | null>('semantic_settings')])
      .then(([current, stored]) => { setStatus(current); setSaved(stored); if (stored) { setBaseUrl(stored.base_url); setModel(stored.model) } })
      .catch(() => setMessage('无法读取已保存的模型配置，请检查 Windows 凭据管理器。'))
      .finally(() => setLoading(false))
  }, [desktop])
  async function save(event: React.FormEvent) {
    event.preventDefault()
    setSaving(true); setMessage('')
    try {
      const next = await invoke<Status>('configure_semantic', { baseUrl, model, apiKey })
      setStatus(next); setSaved({ base_url: baseUrl.trim(), model: model.trim(), has_saved_key: true }); setApiKey(''); setMessage('模型配置已保存并应用。')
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
  return <div className="settings-overlay" onMouseDown={event => { if (event.target === event.currentTarget) onClose() }} onKeyDown={event => { if (event.key === 'Escape') onClose() }}>
    <section className="settings-dialog" role="dialog" aria-modal="true" aria-labelledby="settings-title">
      <header className="settings-header"><h2 id="settings-title">设置</h2><button ref={close} className="settings-close" aria-label="关闭设置" onClick={onClose}>×</button></header>
      <div className="settings-layout">
        <nav className="settings-nav" aria-label="设置分类"><div className="settings-nav-active"><span aria-hidden="true">◈</span> 模型</div></nav>
        <div className="settings-content">
          <div className="settings-heading"><div><span className="settings-eyebrow">AI INSIGHTS</span><h3>模型</h3><p>配置用于节点 AI 解读的模型接口。</p></div><span className={`settings-status ${status?.configured ? 'configured' : ''}`}><i />{status?.configured ? '已配置' : '未配置'}</span></div>
          {status?.configured && <div className="settings-current"><span>当前使用</span><strong>{status.model}</strong><small>{status.endpoint_origin}</small></div>}
          <form className="settings-card" onSubmit={save}>
            <div className="settings-card-title"><div><h4>自定义模型 API</h4><p>连接兼容 OpenAI Chat Completions 的模型服务。</p></div><span className="settings-protocol">HTTPS</span></div>
            <label>API 地址<input value={baseUrl} onChange={event => setBaseUrl(event.target.value)} type="url" placeholder="https://api.example.com/v1" required autoComplete="url" /><small>填写服务的 API 基础地址，须使用 HTTPS。</small></label>
            <label>API 协议<input value="OpenAI Chat Completions" readOnly /></label>
            <label>模型名称<input value={model} onChange={event => setModel(event.target.value)} placeholder="例如：模型 ID" required autoComplete="off" /><small>模型需支持 JSON object 响应格式。</small></label>
            <label>API 密钥<input value={apiKey} onChange={event => setApiKey(event.target.value)} type="password" placeholder={saved?.has_saved_key ? '已保存，留空则保留原密钥' : '输入 API 密钥'} required={!saved?.has_saved_key} autoComplete="off" /><small>更改 API 地址时，请重新输入密钥。</small></label>
            <div className="settings-note">配置保存在当前 Windows 用户的凭据管理器中，重启后自动加载。生成解读前仍需确认发送的数据。</div>
            {!desktop && <p className="settings-message">浏览器预览无法配置模型，请在桌面应用中设置。</p>}
            {message && <p className="settings-message" role="status">{message}</p>}
            <div className="settings-actions"><button type="button" onClick={onClose}>取消</button><button type="submit" disabled={!desktop || saving || loading}>{saving ? '保存中…' : '保存配置'}</button></div>
          </form>
        </div>
      </div>
    </section>
  </div>
}
