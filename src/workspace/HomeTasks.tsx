import { useLayoutEffect, useRef, useState } from 'react'
import type { Summary } from './gateway'

type Props = {
  sessions: Summary[]
  onOpen: (session: string) => void
  onDelete?: (sessions: string[]) => Promise<void>
}

export function HomeTasks({ sessions, onOpen, onDelete }: Props) {
  const [managing, setManaging] = useState(false)
  const [checked, setChecked] = useState<Set<string>>(() => new Set())
  const [confirm, setConfirm] = useState<Summary[] | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const dialog = useRef<HTMLDialogElement>(null)
  const cancelButton = useRef<HTMLButtonElement>(null)
  const manageButton = useRef<HTMLButtonElement>(null)
  const deleteButton = useRef<HTMLButtonElement>(null)
  const restoreFocus = useRef(false)
  const managingTasks = managing && sessions.length > 0
  const selected = sessions.filter(item => item.status === 'done' && checked.has(item.session))
  const done = sessions.filter(item => item.status === 'done')

  useLayoutEffect(() => {
    if (confirm) {
      dialog.current?.showModal()
      cancelButton.current?.focus()
    } else if (restoreFocus.current) {
      restoreFocus.current = false
      if (deleteButton.current && !deleteButton.current.disabled) deleteButton.current.focus()
      else manageButton.current?.focus()
    }
  }, [confirm])

  function toggle(session: string) {
    setChecked(previous => {
      const next = new Set(previous)
      if (next.has(session)) next.delete(session)
      else next.add(session)
      return next
    })
  }

  function finish() {
    setManaging(false)
    setChecked(new Set())
  }

  function closeDialog() {
    restoreFocus.current = true
    setConfirm(null)
  }

  async function deleteTasks() {
    if (!confirm || !onDelete || busy) return
    setBusy(true)
    setError('')
    try {
      await onDelete(confirm.map(item => item.session))
      setNotice(`已删除 ${confirm.length} 项任务`)
      setChecked(new Set())
      if (sessions.length === confirm.length) setManaging(false)
      closeDialog()
    } catch (cause) {
      const code = cause instanceof Error ? cause.message : String(cause)
      setError(code === 'task_running' ? '选中的任务仍在接收上报，请完成后重试。' :
        code === 'task_missing' ? '所选任务已发生变化，请取消后重新选择。' : '删除未能确认，请检查本地网关后重试。')
    } finally {
      setBusy(false)
    }
  }

  return <section className="card" aria-label="真实任务">
    <div className="card-h">
      <div>
        <span className="eyebrow">任务</span>
        <h2>真实任务</h2>
        <p className="card-sub">{sessions.length} 项任务 · {sessions.length - done.length} 项进行中</p>
      </div>
      {onDelete && <button ref={manageButton} className="btn" type="button" aria-pressed={managingTasks}
        aria-disabled={!sessions.length} onClick={() => {
          if (!sessions.length) return
          if (managingTasks) finish()
          else { setNotice(''); setManaging(true) }
        }}>管理</button>}
    </div>
    <div className="b-thead" aria-hidden="true"><span /><span>任务</span><span>项目</span><span>状态</span><span>事件</span><span /></div>
    <div className="b-table">
      {sessions.length ? sessions.map(item => managingTasks
        ? <label key={item.session} className="b-tr pick">
          <input type="checkbox" checked={item.status === 'done' && checked.has(item.session)}
            disabled={item.status !== 'done'} onChange={() => toggle(item.session)} />
          <span className="tname">{item.title}</span>
          <span className="tmeta" aria-hidden="true">{item.project ?? '未记录项目'}</span>
          <span aria-hidden="true">{item.status === 'done' ? <span className="pill ok">已完成</span> : <span className="thint">完成后可删除</span>}</span>
          <span className="tseq" aria-hidden="true">{item.last_seq}</span>
          <span aria-hidden="true" />
        </label>
        : <button className="b-tr" type="button" key={item.session} onClick={() => { finish(); onOpen(item.session) }}>
          <i className={`dot ${item.status === 'done' ? 'done' : ''}`} aria-hidden="true" />
          <span className="tname">{item.title}</span>
          <span className="tmeta" aria-hidden="true">{item.project ?? '未记录项目'}</span>
          <span aria-hidden="true"><span className={`pill ${item.status === 'done' ? 'ok' : 'run'}`}>{item.status === 'done' ? '已完成' : '进行中'}</span></span>
          <span className="tseq" aria-hidden="true">{item.last_seq}</span>
          <span className="chev" aria-hidden="true">›</span>
        </button>) : <div className="empty"><strong>暂无真实任务</strong>Agent 上报任务后，任务会出现在这里。</div>}
      {sessions.length > 0 && <p className="listhint">点击任务进入工作台，查看层级视图与调用视图。</p>}
    </div>
    <div className="b-foot">
      {notice ? <span className="notice" role="status">{notice}</span> : <span className="card-sub">点击任务进入工作台。</span>}
      {managingTasks && <div className="acts">
        <button ref={deleteButton} className="btn danger" type="button" disabled={!selected.length} onClick={() => {
          setError('')
          setNotice('')
          setConfirm(selected)
        }}>删除选中的 {selected.length} 项</button>
        <button className="btn" type="button" onClick={() => { finish(); manageButton.current?.focus() }}>完成</button>
      </div>}
    </div>
    {confirm && <dialog ref={dialog} className="task-delete-dialog" aria-labelledby="task-delete-title"
      aria-describedby="task-delete-description" onCancel={event => { event.preventDefault(); if (!busy) closeDialog() }}>
      <h2 id="task-delete-title">删除这 {confirm.length} 项任务？</h2>
      <ul>{confirm.map(item => <li key={item.session}>{item.title}</li>)}</ul>
      <p id="task-delete-description">此操作将永久删除 MindTrail 中的任务记录和关联的本地分析结果。项目文件会保留。</p>
      {error && <p className="task-delete-error" role="alert">{error}</p>}
      <div className="acts">
        <button ref={cancelButton} className="btn" type="button" disabled={busy} onClick={closeDialog}>取消</button>
        <button className="btn danger" type="button" disabled={busy} onClick={() => void deleteTasks()}>{busy ? '正在删除…' : '删除'}</button>
      </div>
    </dialog>}
  </section>
}
