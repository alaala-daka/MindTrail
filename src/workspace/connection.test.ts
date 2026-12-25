import { expect, it } from 'vitest'
import { agentMcpConfig, codexMcpConfig } from './connection'

it('quotes Windows and Unicode paths without embedding a token', () => {
  const value=codexMcpConfig('C:\\Program Files\\MindTrail\\producer\\mindtrail-producer.exe','codex')
  expect(value).toContain('command = "C:\\\\Program Files\\\\MindTrail\\\\producer\\\\mindtrail-producer.exe"')
  expect(value).not.toMatch(/token/i)
  expect(codexMcpConfig('C:\\中文目录\\a\'"b.exe','a_1-2')).toContain('中文目录')
})
it('rejects control characters and unsafe Windows queue names', () => {
  for (const queue of ['', 'A', 'con', 'com1', 'lpt9', 'a/b', 'x'.repeat(65)]) expect(() => codexMcpConfig('C:\\ok.exe',queue)).toThrow()
  expect(() => codexMcpConfig('C:\\bad\npath.exe','codex')).toThrow()
})

it('generates the correct manual transport and queue for every added client', () => {
  const path = 'C:\\中文 目录\\MindTrail\\producer.exe'
  for (const id of ['deepseek_harness', 'omp', 'cursor', 'gemini_cli', 'antigravity', 'vs_code', 'opencode'] as const) {
    const config = agentMcpConfig(id, path)
    const args = ['mcp', '--queue', id]
    if (id === 'deepseek_harness') {
      expect(config).toContain("- insert:\n    - id: mcp-mindtrail")
      expect(config).toContain("name: '@deepseek-ai/dsh-mcp-client'")
      expect(config).toContain('command: ' + JSON.stringify(path))
      expect(config).toContain('args: ' + JSON.stringify(args))
    } else if (id === 'opencode') {
      expect(JSON.parse(config).mcp.mindtrail).toEqual({ type: 'local', command: [path, ...args], enabled: true })
    } else if (id === 'vs_code') {
      expect(JSON.parse(config).servers.mindtrail).toEqual({ type: 'stdio', command: path, args })
    } else {
      expect(JSON.parse(config).mcpServers.mindtrail).toEqual({ command: path, args })
    }
  }
})
