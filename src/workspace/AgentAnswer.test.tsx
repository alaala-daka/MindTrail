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
