import { spawn } from 'node:child_process'
import { mkdir, readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

const [fixture, producer] = process.argv.slice(2)
const root = join(fixture, 'state')
const home = join(fixture, 'codex-home')
await mkdir(home)
const config = `mcp_servers.fixture={command=${JSON.stringify(producer)},args=["mcp","--queue","codex"],env={MINDTRAIL_TEST_ROOT=${JSON.stringify(root)}}}`
// Start without inherited API keys or the user's Codex configuration.
const env = { CODEX_HOME: home }
for (const key of ['PATH', 'SystemRoot', 'TEMP', 'TMP', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'ComSpec', 'PATHEXT']) {
  if (process.env[key]) env[key] = process.env[key]
}
const child = spawn('codex.exe', ['app-server', '-c', config], { cwd: fixture, env, stdio: ['pipe', 'pipe', 'ignore'] })
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
let seq = 0
async function call(method, params) {
  const id = ++seq
  child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n')
  for (;;) {
    const line = await lines.next()
    if (line.done) throw Error(`Codex closed during ${method}`)
    const message = JSON.parse(line.value)
    if (message.id !== id) continue
    if (message.error) throw Error(`${method}: ${message.error.code} ${message.error.message}`)
    return message.result
  }
}
const deadline = setTimeout(() => child.kill(), 45000)
try {
  await call('initialize', { clientInfo: { name: 'mindtrail_preflight', version: '1' }, capabilities: { experimentalApi: true } })
  child.stdin.write('{"jsonrpc":"2.0","method":"initialized"}\n')
  const { thread } = await call('thread/start', { ephemeral: true, cwd: fixture, approvalPolicy: 'never', sandbox: 'read-only' })
  const threadId = thread.id
  const inventory = await call('mcpServerStatus/list', { threadId, serverName: 'fixture' })
  const expectedTools = [
    'trace_api', 'trace_call', 'trace_done', 'trace_file', 'trace_intent',
    'trace_task_done', 'trace_task_start', 'trace_workspace',
  ]
  const discoveredTools = Object.keys(inventory.data.find(s => s.name === 'fixture')?.tools ?? {}).sort()
  if (JSON.stringify(discoveredTools) !== JSON.stringify(expectedTools)) throw Error('unexpected fixture tool inventory')
  const result = await call('mcpServer/tool/call', { threadId, server: 'fixture', tool: 'trace_task_start',
    arguments: { session: 'preflight', operation_id: 'first', title: 'T', goal: 'G', project: 'P' } })
  if (result.structuredContent?.status !== 'committed') throw Error('missing committed receipt')
  const { port, token } = JSON.parse(await readFile(join(root, 'endpoint.json'), 'utf8'))
  const response = await fetch(`http://127.0.0.1:${port}/v1/sessions/preflight/events`, { headers: { Authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(3000) })
  if (!response.ok || (await response.json()).events.length !== 1) throw Error('gateway event readback failed')
} finally {
  clearTimeout(deadline)
  child.stdin.end()
  child.kill()
}
