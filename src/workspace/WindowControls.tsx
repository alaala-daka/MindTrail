import { useEffect, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'

const appWindow = isTauri() ? getCurrentWindow() : null

export function WindowControls() {
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    if (!appWindow) return
    const sync = () => { void appWindow.isMaximized().then(setMaximized, () => {}) }
    sync()
    const listening = appWindow.onResized(sync)
    return () => { void listening.then(off => off(), () => {}) }
  }, [])
  if (!appWindow) return null
  return (
    <div className="window-controls">
      <button type="button" tabIndex={-1} aria-label="最小化" onClick={() => void appWindow.minimize()}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" stroke="currentColor" strokeWidth="1" /></svg>
      </button>
      <button type="button" tabIndex={-1} aria-label={maximized ? '向下还原' : '最大化'} onClick={() => void appWindow.toggleMaximize()}>
        {maximized
          ? <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M2.5 2.5v-2h7v7h-2" fill="none" stroke="currentColor" /><rect x="0.5" y="2.5" width="7" height="7" fill="none" stroke="currentColor" /></svg>
          : <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" fill="none" stroke="currentColor" /></svg>}
      </button>
      <button type="button" tabIndex={-1} className="window-close" aria-label="关闭" onClick={() => void appWindow.close()}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" strokeWidth="1" /></svg>
      </button>
    </div>
  )
}
