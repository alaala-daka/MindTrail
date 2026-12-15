import { expect, it } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import { AgentAnswer } from './AgentAnswer'

const answer = [
  '**上报事实**',
  '事件只说明了 `snake.js` 被创建。',
  '1. 位置核对：实际实现位于根目录。',
  '   - 读取的元素选择器：`#board`。',
  '## 源码观察',
  '---',
  '```js',
  'const ready = 1 < 2',
  '```',
  '尾部 <script>fixture</script>',
].join('\n')

it('renders agent answers as blocks and keeps raw text escaped', () => {
  const html = renderToStaticMarkup(<AgentAnswer text={answer} />)
  expect(html).toContain('<strong>上报事实</strong>')
  expect(html).toContain('<code>snake.js</code>')
  expect(html).toContain('<h4>源码观察</h4>')
  expect(html).toContain('<hr/>')
  expect(html).toContain('<pre><code>const ready = 1 &lt; 2</code></pre>')
  expect(html).toContain('<ol><li>位置核对：实际实现位于根目录。<ul><li>读取的元素选择器：<code>#board</code>。</li></ul></li></ol>')
  expect(html).toContain('尾部 &lt;script&gt;fixture&lt;/script&gt;')
  expect(html).not.toContain('<script>')
})

it('keeps plain answers in a single paragraph', () => {
  const html = renderToStaticMarkup(<AgentAnswer text={'任务 a · beta 的回答 <script>fixture</script>'} />)
  expect(html).toBe('<div class="agent-answer"><p>任务 a · beta 的回答 &lt;script&gt;fixture&lt;/script&gt;</p></div>')
})

it('renders wrapped Markdown as a table, preserving pipes in code and escaping HTML', () => {
  const text = [
    '## `tools.rs` 的函数与作用',
    '以下为源码观察',
    '| 函数 | 签名 | 作用 |',
    '| :--- | --- | ---: |',
    '| `field_schema` | `A | B` | 生成 **属性**<br>甲\\|乙 |',
    '| normalize_tool | fn() | <script>x</script> |',
    '### 主要作用',
  ].join('\n')
  for (const body of [text, text.replace(/\n/g, '\\n')]) {
    const html = renderToStaticMarkup(<AgentAnswer text={JSON.stringify({ text: body, referenceIds: ['S1'] })} />)
    expect(html).toContain('<h4><code>tools.rs</code> 的函数与作用</h4>')
    expect(html).toContain('<th scope="col">函数</th>')
    expect(html).toContain('<td data-label="签名"><code>A | B</code></td>')
    expect(html).toContain('<strong>属性</strong><br/>甲|乙')
    expect(html).toContain('&lt;script&gt;x&lt;/script&gt;')
    expect(html).toContain('<h5>主要作用</h5>')
    expect(html).not.toContain('referenceIds')
  }
})

it('recovers Markdown with unescaped JSON examples without changing code blocks', () => {
  const broken = '{"text":"## 接口\\n默认 `{"type":"string"}`","referenceIds":["S1"]}'
  const html = renderToStaticMarkup(<AgentAnswer text={broken} />)
  expect(html).toContain('<h4>接口</h4>')
  expect(html).toContain('<code>{&quot;type&quot;:&quot;string&quot;}</code>')
  const code = '```json\n{"type":"string"}\n```'
  expect(renderToStaticMarkup(<AgentAnswer text={code} />)).toContain('<pre><code>')
})
