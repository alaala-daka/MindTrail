import { invoke } from '@tauri-apps/api/core'

export type GatewayStatus = { status: 'ready'; store_id: string } | { status: 'unavailable'; message: string }
export type ConnectionStatus = { gateway: GatewayStatus; producer_path: string | null; producer_available: boolean; data_path: string }
export type ConnectionCheck = { status: 'passed' | 'failed'; checks: { name: string; status: 'passed' | 'failed'; code: string | null }[] }
export type AgentConnection = { config_path: string; already_configured: boolean; launch_requested: boolean }

const cliCheck = '在项目目录开启新会话，然后用 /mcp 查看 mindtrail 工具。'
const qoderIdeCheck = '在 IDE 设置的 MCP 页面查看 mindtrail。若列表没有更新，请重开 IDE。'
export const agentClients = {
  codex: { name: 'Codex', queue: 'codex', check: '在新会话的 MCP 设置或 CLI 的 /mcp 中查看 mindtrail 工具。' },
  claude_code: { name: 'Claude Code', queue: 'claude_code', typed: true, check: cliCheck },
  qoder_ide: { name: 'Qoder IDE', queue: 'qoder_ide', check: qoderIdeCheck },
  qoder_cli: { name: 'Qoder CLI', queue: 'qoder_cli', check: '在会话中运行 /mcp reload，再用 /mcp 查看 mindtrail。' },
  qoder_cn_ide: { name: 'Qoder CN IDE', queue: 'qoder_cn_ide', check: qoderIdeCheck },
  qoder_cn_cli: { name: 'Qoder CN CLI', queue: 'qoder_cn_cli', check: '在会话中运行 /mcp reload，再用 /mcp 查看 mindtrail。' },
  workbuddy: { name: 'WorkBuddy', queue: 'workbuddy', typed: true, check: '在 WorkBuddy 的「连接器 → 自定义连接器」中查看 mindtrail。' },
  workbuddy_code_ide: { name: 'WorkBuddy Code IDE', queue: 'workbuddy_code_ide', check: '在聊天设置的「MCP → 我的 MCP」中查看 mindtrail。' },
  workbuddy_code_cli: { name: 'WorkBuddy Code CLI', queue: 'workbuddy_code_cli', typed: true, check: cliCheck },
} as const
export type AgentClient = keyof typeof agentClients

export const connectionStatus = () => invoke<ConnectionStatus>('connection_status')
export const connectionCheck = () => invoke<ConnectionCheck>('connection_check')
export const connectAgent = (client: AgentClient) => invoke<AgentConnection>('connect_agent', { client })

function validateProducerPath(path: string) {
  if (!/^(?:[A-Za-z]:\\|\\\\[^\\]+\\[^\\]+\\)/u.test(path) || /[\u0000-\u001f\u007f]/u.test(path) || [...path].some(c => { const n=c.codePointAt(0)!; return n>=0xd800 && n<=0xdfff })) throw new Error('invalid_path')
}

export function codexMcpConfig(path: string, queue: string): string {
  validateProducerPath(path)
  if (!/^[a-z0-9_-]{1,64}$/.test(queue) || /^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])$/.test(queue)) throw new Error('invalid_queue')
  return `[mcp_servers.mindtrail]\ncommand = ${JSON.stringify(path)}\nargs = ["mcp", "--queue", ${JSON.stringify(queue)}]\n`
}

export function agentMcpConfig(client: AgentClient, path: string): string {
  const target = agentClients[client]
  const command = path.replace(/^\\\\\?\\UNC\\/u, '\\\\').replace(/^\\\\\?\\(?=[A-Za-z]:\\)/u, '')
  if (client === 'codex') return codexMcpConfig(command, target.queue)
  validateProducerPath(command)
  const server = { command, args: ['mcp', '--queue', target.queue] }
  return JSON.stringify({ mcpServers: { mindtrail: 'typed' in target ? { type: 'stdio', ...server } : server } }, null, 2)
}
