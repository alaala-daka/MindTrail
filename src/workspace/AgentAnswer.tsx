import { Fragment, type ReactNode } from 'react'

const INLINE = /`([^`]+)`|\*\*([^*]+)\*\*/g
const ITEM = /^(\s*)(?:([-*+])|(\d+)[.)])\s+(.*)$/
const HEADING = /^(#{1,6})\s+(.*)$/
const RULE = /^\s*(?:-{3,}|\*{3,}|_{3,})\s*$/
const FENCE = /^\s*```/

type Item = { ordered: boolean; text: string[]; children: Item[] }

function inline(text: string): ReactNode[] {
  const nodes: ReactNode[] = []
  let cursor = 0
  for (const match of text.matchAll(INLINE)) {
    const start = match.index
    if (start > cursor) nodes.push(text.slice(cursor, start))
    nodes.push(match[1] === undefined ? <strong key={start}>{match[2]}</strong> : <code key={start}>{match[1]}</code>)
    cursor = start + match[0].length
  }
  if (cursor < text.length) nodes.push(text.slice(cursor))
  return nodes
}

function withBreaks(lines: readonly string[]): ReactNode {
  return lines.map((line, index) => <Fragment key={index}>{index > 0 && <br />}{inline(line)}</Fragment>)
}

function indentOf(line: string): number {
  const match = line.match(ITEM)
  return match ? match[1].replace(/\t/g, '    ').length : 0
}

function parseItems(source: readonly string[], start: number, base: number): { items: Item[]; next: number } {
  const items: Item[] = []
  let index = start
  while (index < source.length) {
    const line = source[index]
    const match = line.match(ITEM)
    if (match) {
      const indent = indentOf(line)
      if (indent < base) break
      if (indent > base && items.length) {
        const nested = parseItems(source, index, indent)
        items[items.length - 1].children.push(...nested.items)
        index = nested.next
        continue
      }
      items.push({ ordered: match[3] !== undefined, text: [match[4]], children: [] })
      index++
      continue
    }
    if (!line.trim()) {
      const next = source[index + 1]
      if (next && ITEM.test(next) && indentOf(next) >= base) { index++; continue }
      break
    }
    if (!items.length || FENCE.test(line) || HEADING.test(line) || RULE.test(line)) break
    let open = items[items.length - 1]
    while (open.children.length) open = open.children[open.children.length - 1]
    open.text.push(line.trim())
    index++
  }
  return { items, next: index }
}

function renderItems(items: Item[], key: string): ReactNode {
  const List = items[0].ordered ? 'ol' : 'ul'
  return <List key={key}>
    {items.map((item, index) => <li key={index}>
      {withBreaks(item.text)}
      {item.children.length > 0 && renderItems(item.children, `${key}-${index}`)}
    </li>)}
  </List>
}

export function AgentAnswer({ text }: { text: string }) {
  const source = text.replace(/\r\n?/g, '\n').split('\n')
  const nodes: ReactNode[] = []
  let index = 0
  while (index < source.length) {
    const line = source[index]
    if (!line.trim()) { index++; continue }
    if (FENCE.test(line)) {
      const code: string[] = []
      index++
      while (index < source.length && !FENCE.test(source[index])) code.push(source[index++])
      if (index < source.length) index++
      nodes.push(<pre key={nodes.length}><code>{code.join('\n')}</code></pre>)
      continue
    }
    if (RULE.test(line)) {
      nodes.push(<hr key={nodes.length} />)
      index++
      continue
    }
    const heading = line.match(HEADING)
    if (heading) {
      const content = inline(heading[2])
      const level = heading[1].length
      nodes.push(level <= 1 ? <h3 key={nodes.length}>{content}</h3> : level === 2 ? <h4 key={nodes.length}>{content}</h4> : <h5 key={nodes.length}>{content}</h5>)
      index++
      continue
    }
    if (ITEM.test(line)) {
      const parsed = parseItems(source, index, indentOf(line))
      nodes.push(renderItems(parsed.items, String(nodes.length)))
      index = parsed.next
      continue
    }
    const paragraph: string[] = []
    while (index < source.length && source[index].trim() && !FENCE.test(source[index]) && !RULE.test(source[index]) && !HEADING.test(source[index]) && !ITEM.test(source[index])) paragraph.push(source[index++])
    nodes.push(<p key={nodes.length}>{withBreaks(paragraph)}</p>)
  }
  return <div className="agent-answer">{nodes}</div>
}
