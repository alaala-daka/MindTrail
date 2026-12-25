import { invoke, isTauri } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import { agentClients, type AgentClient } from './connection'

const report = '通过 MindTrail MCP 上报本次任务的项目根目录、执行进度和验证结果，结束时明确上报任务状态。'
type Status = { path: string; state: 'missing' | 'installed' | 'conflict' }
const labels = { missing: '未配置', installed: '已配置', conflict: '目录冲突', unsupported: '暂不支持', preview: '浏览器预览', error: '操作失败', checking: '检测中', installing: '配置中' }

function request(target: AgentClient, install: boolean) {
  return invoke<Status>('mindtrail_skill', { client: target, install })
}

export function SkillCard({ target }: { target: AgentClient }) {
  const [status, setStatus] = useState<Status | null>(null)
  const [phase, setPhase] = useState<keyof typeof labels>(isTauri() ? 'checking' : 'preview')
  const [copy, setCopy] = useState('复制提示词')
  useEffect(() => {
    if (phase !== 'checking' && phase !== 'installing') return
    let live = true
    request(target, phase === 'installing').then(result => {
      if (live) { setStatus(result); setPhase(result.state) }
    }, error => {
      if (live) setPhase(error === 'unsupported' ? 'unsupported' : 'error')
    })
    return () => { live = false }
  }, [phase, target])

  const text = phase === 'installed' ? `请使用 mindtrail-trace Skill，${report}` : `请${report}`
  useEffect(() => { setCopy('复制提示词') }, [text])
  async function copyPrompt() {
    try { await navigator.clipboard.writeText(text); setCopy('已复制') }
    catch { setCopy('请手动复制') }
  }
  return <section className="card skill-card" aria-label="MindTrail Skill">
    <div className="card-h">
      <div><span className="eyebrow">SKILL / {agentClients[target].name}</span><h2>MindTrail Skill</h2></div>
      <span role="status" className={`pill ${phase === 'installed' ? 'ok' : phase === 'conflict' || phase === 'error' ? 'err' : ''}`}>{labels[phase]}</span>
    </div>
    <p className="card-sub">为当前用户的所有项目提供任务上报指引。实际发送进度需要连接 MCP。</p>
    {status && <code className="code">{status.path}</code>}
    {phase === 'preview' && <p className="card-sub">请在 MindTrail 桌面端配置 Skill。</p>}
    {phase === 'unsupported' && <p className="card-sub">该客户端暂不支持自动安装，可连接 MCP 后使用下方提示词。</p>}
    {phase === 'installed' && <p className="msg">文件已就绪，请在新会话中确认 Agent 能识别 mindtrail-trace。</p>}
    {phase === 'conflict' && <p role="alert">目录存在链接或文件与内置版本不一致。已保留原内容，请核对目录后重新检测。</p>}
    {phase === 'error' && <p role="alert">无法读取或写入用户目录，请检查文件权限。</p>}
    <div className="b-acts">
      {(phase === 'missing' || phase === 'installing') &&
        <button className="btn primary" type="button" disabled={phase === 'installing'} onClick={() => setPhase('installing')}>
          {phase === 'installing' ? '配置中…' : '一键配置 MindTrail Skill'}
        </button>}
      {['installed', 'conflict', 'error'].includes(phase) &&
        <button className="btn" type="button" onClick={() => setPhase('checking')}>重新检测</button>}
    </div>
    <div className="skill-reminder">
      <div className="card-h">
        <strong>每次开始新项目时，请明确告诉 Agent 向 MindTrail 上报。</strong>
        <button type="button" onClick={copyPrompt}>{copy}</button>
      </div>
      <p>{text}</p>
    </div>
  </section>
}
