import { useEffect, useState } from 'react'
import { connectionStatus, type ConnectionStatus } from './connection'

export function useConnectionStatus() {
  const [status, setStatus] = useState<ConnectionStatus | null>(null)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    let live = true
    void connectionStatus().then(
      value => { if (live) { setStatus(value); setFailed(false) } },
      () => { if (live) setFailed(true) },
    )
    return () => { live = false }
  }, [])
  return { status, failed }
}
