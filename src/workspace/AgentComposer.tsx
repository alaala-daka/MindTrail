import { useRef, useState } from 'react'
import type { SessionProjection } from '../domain/project'
import type { TaskAgentProps } from './InsightAgentPanel'
import './agent-composer.css'

const paths = {
  add: 'M5 12h14M12 5v14',
  clip: 'M20 11 11 20a6 6 0 0 1-8-8L13 2a4 4 0 0 1 6 6L9 18a2 2 0 0 1-3-3l9-9',
  expand: 'M14 4h6v6m0-6-6 6M4 14v6h6m-6 0 6-6',
  shrink: 'M20 10h-6V4m0 6 6-6M4 14h6v6m0-6-6 6',
  chat: 'M3 4h18v13H9l-6 4Z M7 9h10M7 13h6',
  send: 'M12 20V4M5 11l7-7 7 7',
  stop: 'M6 6h12v12H6Z',
  down: 'M6 9l6 6 6-6',
}
function Icon({ name }: { name: keyof typeof paths }) {
  return <svg aria-hidden="true" viewBox="0 0 24 24" stroke="currentColor" fill={name === 'stop' ? 'currentColor' : 'none'} strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d={paths[name]} /></svg>
}

const modes = { 问答: '', 代码审查: '请以代码审查的方式回答，指出风险和改进建议。', 调用分析: '请结合调用链、参数和返回值分析。' }
const prompts = { 解释参数: '请解释这个接口的参数和返回值。', 梳理调用链: '请梳理当前节点的上下游调用链。', 分析失败原因: '请根据已有事件分析失败原因。' }

export function AgentComposer({ agent, session, drawerNode }: { agent: TaskAgentProps; session: SessionProjection; drawerNode: string }) {
  const { controller, task, input } = agent
  const view = controller.view(task)
  const running = view.turns.find(turn => turn.status === 'running')
  const [draft, setDraft] = useState('')
  const [mode, setMode] = useState<keyof typeof modes>('问答')
  const [target, setTarget] = useState<string | null>(null)
  const [menu, setMenu] = useState<'nodes' | 'mode' | null>(null)
  const [expanded, setExpanded] = useState(false)
  const [error, setError] = useState('')
  const [reading, setReading] = useState(false)
  const editor = useRef<HTMLTextAreaElement>(null)
  const file = useRef<HTMLInputElement>(null)
  const nodeId = target ?? controller.sendNode(input)
  const message = [modes[mode], draft.trim()].filter(Boolean).join('\n')
  const length = Array.from(message).length
  const disabled = reading || running || !nodeId || !controller.canRetry(task, nodeId) ||
    !input?.ready || !controller.provider?.configured || !view.workspace?.confirmed || view.confirming || !draft.trim() || length > 2000
  const model = controller.provider?.model || '模型设置'
  function append(text: string) {
    setDraft(old => old ? old + '\n' + text : text)
    setError('')
    editor.current?.focus()
  }
  async function insertFile(source: File) {
    setReading(true)
    setError('')
    try {
      if (source.size > 8000) throw new Error()
      const text = new TextDecoder('utf-8', { fatal: true }).decode(await source.arrayBuffer())
      if (!text.trim() || text.includes('\0') || Array.from(text).length > 2000) throw new Error()
      append('【' + source.name + '】\n' + text)
    } catch {
      setError('请选择不超过 2,000 字符的非空 UTF-8 文本文件，或粘贴所需片段。')
    } finally {
      setReading(false)
    }
  }
  return <form className="mt-compose" onSubmit={e => {
    e.preventDefault()
    if (!disabled && nodeId && controller.sendMessage(task, message, nodeId)) {
      setDraft('')
      setTarget(null)
      setMenu(null)
      setError('')
    }
  }} onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) setMenu(null) }}
    onKeyDown={e => {
      if (e.key === 'Escape' && menu) {
        e.stopPropagation()
        setMenu(null)
        editor.current?.focus()
      }
    }}>
    <div className="mt-prompts">{Object.entries(prompts).map(([label, text]) =>
      <button key={label} type="button" onClick={() => append(text)}>{label}</button>)}</div>
    {nodeId && (target || nodeId !== drawerNode) && <div className="mt-target">本轮节点 · {session.nodes.get(nodeId)?.title ?? nodeId}
      {target && <button type="button" aria-label="取消指定节点" onClick={() => setTarget(null)}>×</button>}</div>}
    {!nodeId && <small>请选择已上报的任务节点。</small>}
    {input && !input.ready && <small role="status">正在补读事件，完成后即可提问。</small>}
    <div className="mt-box">
      <textarea ref={editor} aria-label="向任务 Agent 提问" placeholder="向 Agent 提问，输入 @ 选择本轮节点…" rows={expanded ? 7 : 2}
        value={draft} onChange={e => {
          setDraft(e.target.value)
          setError('')
          setMenu((e.nativeEvent as InputEvent).data === '@' ? 'nodes' : null)
        }}
        onKeyDown={e => {
          if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return
          if (e.key !== 'Enter' || e.shiftKey) return
          e.preventDefault()
          if (menu) { setMenu(null); return }
          if (!e.repeat && !disabled) e.currentTarget.form?.requestSubmit()
        }} />
      <div className="mt-tools">
        <button type="button" className="mt-add" title="选择本轮节点" aria-expanded={menu === 'nodes'} onClick={() => setMenu(menu === 'nodes' ? null : 'nodes')}><Icon name="add" /></button>
        <input hidden ref={file} type="file" onChange={e => {
          const chosen = e.target.files?.[0]
          e.target.value = ''
          if (chosen) void insertFile(chosen)
        }} />
        <button type="button" title="插入文本文件内容，发送前请检查敏感信息" disabled={reading} onClick={() => file.current?.click()}><Icon name="clip" /></button>
        <button type="button" aria-expanded={menu === 'mode'} title={modes[mode] || '选择提问模式'} onClick={() => setMenu(menu === 'mode' ? null : 'mode')}><Icon name="chat" />{mode}<Icon name="down" /></button>
        <button className="mt-model" type="button" title={'打开模型设置 · ' + model} onClick={agent.onSettings}><span>{model}</span><Icon name="down" /></button>
        <button type="button" title={expanded ? '收起输入框' : '展开输入框'} onClick={() => setExpanded(!expanded)}><Icon name={expanded ? 'shrink' : 'expand'} /></button>
        {running ? <button key="stop" type="button" className="mt-send" title="停止" aria-label="停止" onClick={() => void controller.cancelTurn(running)}><Icon name="stop" /></button> :
          <button key="send" type="submit" className="mt-send" title="发送" aria-label="发送" disabled={Boolean(disabled)}><Icon name="send" /></button>}
      </div>
      {menu && <div className="mt-options">
        {menu === 'mode' ? (Object.keys(modes) as Array<keyof typeof modes>).map(key =>
          <button key={key} type="button" title={modes[key]} onClick={() => { setMode(key); setMenu(null); editor.current?.focus() }}>{key}</button>) :
          Array.from(session.nodes).filter(([, node]) => node.kind !== 'group').map(([id, node]) =>
            <button key={id} type="button" title={id} onClick={() => {
              const pos = editor.current?.selectionStart ?? 0
              if (draft[pos - 1] === '@') setDraft(draft.slice(0, pos - 1) + draft.slice(pos))
              setTarget(id)
              setMenu(null)
              editor.current?.focus()
            }}>{node.title || id}</button>)}
      </div>}
    </div>
    {error && <small role="alert" className="agent-error">{error}</small>}
    <div className="mt-hint"><span>只读</span><span>Enter 发送　Shift + Enter 换行</span><span className={length > 2000 ? 'agent-error' : ''}>{length} / 2000</span></div>
  </form>
}

