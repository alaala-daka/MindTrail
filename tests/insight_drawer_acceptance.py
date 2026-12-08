from playwright.sync_api import expect


def verify_real_drawer(browser, base_url):
    page = browser.new_page(viewport={'width': 1440, 'height': 900})
    page.goto(f'{base_url}/tests/productization-harness.html')

    def button(name):
        return page.get_by_role('button', name=name, exact=True)

    def open_api(node):
        page.locator(f'.canvas button[data-node-id="{node}"]').click()
        opener = page.locator('.facts').get_by_role('button', name='打开解读', exact=True)
        opener.click()
        expect(page.get_by_role('tab', name='事实')).to_have_attribute('aria-selected', 'true')
        return opener

    def requests(cmd):
        return page.evaluate('(cmd) => window.insightFixture.invocations.filter(item => item.cmd === cmd).map(item => item.data)', cmd)

    button('任务 A').click()
    open_api('alpha')
    drawer = page.get_by_label('节点解读')
    fact = page.get_by_role('tabpanel', name='事实')
    fact_list = fact.locator('.insight-facts')
    card = lambda seq: fact.locator(f'[data-event-seq="{seq}"]')
    toggle = lambda seq: card(seq).locator('.event-toggle')
    expect(toggle(31)).to_have_attribute('aria-expanded', 'true')
    expect(toggle(7)).to_have_attribute('aria-expanded', 'false')
    expect(card(6)).to_contain_text('src/alpha.ts')
    expect(card(7)).to_contain_text('alpha → impl')
    assert not requests('analyze_interface')

    toggle(31).click()
    toggle(13).click()
    card(13).get_by_role('button', name='原始事件').click()
    raw = card(13).locator('pre').inner_text()
    assert '"seq": 13' in raw and '"ts":' in raw and '"session": "a"' in raw and '"payload":' in raw
    assert '"v": 1' in raw and '"signature": "GET /alpha"' in raw

    fact_list.evaluate("""panel => {
      const row = panel.querySelector('[data-event-seq="13"]');
      panel.scrollTop += row.getBoundingClientRect().top - panel.getBoundingClientRect().top + 7;
    }""")
    anchor_before = fact_list.evaluate("""panel => {
      const bounds = panel.getBoundingClientRect();
      const row = [...panel.querySelectorAll('[data-event-card]')].find(row => row.getBoundingClientRect().bottom > bounds.top);
      return [row.dataset.eventSeq, row.getBoundingClientRect().top - bounds.top];
    }""")
    assert anchor_before[0] == '13'
    page.evaluate('window.insightFixture.insertBackdated()')
    expect(card(32)).to_be_attached()
    order = fact.locator('[data-event-card]').evaluate_all('rows => rows.map(row => Number(row.dataset.eventSeq))')
    assert order.index(9) < order.index(32) < order.index(10)
    assert order.count(32) == 1
    anchor_after = fact_list.evaluate("""panel => {
      const bounds = panel.getBoundingClientRect();
      const row = [...panel.querySelectorAll('[data-event-card]')].find(row => row.getBoundingClientRect().bottom > bounds.top);
      return [row.dataset.eventSeq, row.getBoundingClientRect().top - bounds.top];
    }""")
    assert anchor_after[0] == anchor_before[0] and abs(anchor_after[1] - anchor_before[1]) < 1
    expect(toggle(13)).to_have_attribute('aria-expanded', 'true')
    expect(toggle(31)).to_have_attribute('aria-expanded', 'false')
    expect(toggle(32)).to_have_attribute('aria-expanded', 'false')
    expect(card(13).get_by_role('button', name='原始事件')).to_have_attribute('aria-expanded', 'true')

    fact.get_by_role('button', name='模型设置').first.click()
    settings = page.get_by_role('dialog')
    expect(settings.get_by_role('radio', name='当前接口')).to_be_checked()
    settings.get_by_role('textbox', name='API 地址', exact=True).fill('https://model.example.invalid/v1')
    settings.get_by_role('textbox', name='模型名称', exact=True).fill('fixture-model')
    settings.get_by_label('API 密钥', exact=True).fill('fixture-key')
    button('保存配置').click()
    expect(settings.get_by_text('模型配置已保存并应用。')).to_be_visible()
    button('关闭设置').click()
    expect(fact.get_by_text('fixture-model')).to_be_visible()
    expect(fact.get_by_text('https://model.example.invalid')).to_be_visible()
    expect(fact.get_by_text(r'C:\work\repo')).to_be_visible()
    assert not requests('analyze_interface')
    page.evaluate('window.insightFixture.failNextAnalysis()')
    fact.get_by_role('button', name='确认上报目录并授权源码').click()
    expect(card(7).get_by_text('Agent 分析 · 需要重试', exact=True).first).to_be_visible()
    toggle(7).click()
    card(7).locator('summary').click()
    expect(card(7).get_by_text('无法连接模型服务，请重试。')).to_be_visible()
    card(7).get_by_role('button', name='重试分析').click()
    expect(card(7).get_by_text('Agent 补充了接口用途和实现位置。')).to_be_visible()
    calls = requests('analyze_interface')
    assert len(calls) == 2 and {call['context']['nodeId'] for call in calls} == {'alpha'}
    assert requests('confirm_insight_workspace')[-1] == {
        'task': {'storeId': 'fixture-db', 'sessionId': 'a'}, 'candidateSeq': 2, 'root': r'C:\work\repo',
    }
    source = card(7).get_by_role('button', name='src/alpha.ts · 4–5 行')
    source.click()
    preview = fact.get_by_role('region', name='源码引用')
    expect(preview.locator('pre')).to_contain_text('return 204')
    preview.get_by_role('button', name='关闭源码引用').click()
    expect(source).to_be_focused()
    page.evaluate('window.insightFixture.changeSource()')
    source.click()
    expect(preview.get_by_text('当前源码已更新')).to_be_visible()
    preview.get_by_role('button', name='关闭源码引用').click()
    page.evaluate('window.insightFixture.fillEvidence()')
    expect(card(7).get_by_text('已有更新', exact=True)).to_be_visible()
    assert len(requests('analyze_interface')) == 2
    toggle(33).click()
    reported = card(33).get_by_role('button', name='src/alpha.ts:4–5')
    reported.click()
    expect(preview.locator('pre')).to_contain_text('const status = 204')
    expect(card(33)).to_have_attribute('data-source-active', 'true')
    assert requests('read_event_source') == [{'task': {'storeId': 'fixture-db', 'sessionId': 'a'}, 'seq': 33}]
    assert preview.bounding_box()['x'] > card(33).bounding_box()['x']
    assert len(requests('analyze_interface')) == 2
    page.keyboard.press('Escape')
    expect(preview).to_have_count(0)
    expect(reported).to_be_focused()
    expect(toggle(33)).to_have_attribute('aria-expanded', 'true')

    page.locator('.canvas button[data-node-id="beta"]').click()
    expect(drawer.locator('.insight-header')).to_contain_text('GET /alpha')
    facts_tab = page.get_by_role('tab', name='事实')
    agent_tab = page.get_by_role('tab', name='Agent')
    facts_tab.focus()
    page.keyboard.press('ArrowRight')
    expect(agent_tab).to_be_focused()
    expect(agent_tab).to_have_attribute('aria-selected', 'true')
    agent = page.get_by_role('tabpanel', name='Agent')
    expect(agent.get_by_text('本轮发送到')).to_contain_text('GET /beta')
    agent.get_by_role('textbox', name='向任务 Agent 提问').fill('解释 Beta')
    agent.get_by_role('button', name='发送', exact=True).click()
    expect(agent.get_by_role('button', name='停止')).to_be_visible()
    assert requests('send_agent_turn')[-1]['context'] == {'storeId': 'fixture-db', 'sessionId': 'a', 'nodeId': 'beta', 'prefixSeq': 33}

    page.locator('aside.task-list').get_by_role('button', name='任务 C', exact=False).click()
    open_api('gamma')
    page.get_by_role('tab', name='Agent').click()
    page.evaluate("window.insightFixture.completeTurn('a')")
    expect(page.get_by_role('tabpanel', name='Agent').get_by_text('解释 Beta')).to_have_count(0)
    expect(page.get_by_role('tabpanel', name='Agent').get_by_text(r'C:\work\repo')).to_have_count(0)
    assert not requests('cancel_agent_request')
    agent.get_by_role('button', name='手动输入目录').click()
    agent.get_by_label('本机工作区目录').fill(r'C:\work\other')
    agent.get_by_role('button', name='确认此目录并授权源码').click()
    expect(agent.get_by_text('工作区已确认')).to_be_visible()
    assert requests('confirm_insight_workspace')[-1] == {
        'task': {'storeId': 'fixture-db', 'sessionId': 'c'}, 'candidateSeq': None, 'root': r'C:\work\other',
    }

    page.locator('aside.task-list').get_by_role('button', name='任务 A', exact=False).click()
    open_api('alpha')
    agent_tab.click()
    expect(agent.get_by_text('解释 Beta')).to_be_visible()
    expect(agent.locator('.agent-answer')).to_have_text('任务 a · beta 的回答 <script>fixture</script>')
    assert agent.locator('script').count() == 0
    agent.get_by_role('button', name='事件 #5').click()
    expect(agent.locator('.agent-reference pre')).to_contain_text('"signature": "GET /beta"')
    agent.get_by_role('textbox', name='向任务 Agent 提问').fill('停止这轮')
    agent.get_by_role('button', name='发送', exact=True).click()
    agent.get_by_role('button', name='停止').click()
    expect(agent.get_by_text('已停止。', exact=False)).to_be_visible()
    cancellation = requests('cancel_agent_request')[-1]
    sent = requests('send_agent_turn')[-1]
    assert cancellation == {'context': sent['context'], 'requestId': sent['requestId']}
    button('关闭解读').click()
    open_api('alpha')
    expect(facts_tab).to_have_attribute('aria-selected', 'true')
    page.close()

    page = browser.new_page(viewport={'width': 1024, 'height': 720})
    page.goto(f'{base_url}/tests/productization-harness.html')
    button('任务 A').click()
    opener = open_api('alpha')
    closer = button('关闭解读')
    expect(closer).to_be_focused()
    page.keyboard.press('Tab')
    expect(page.get_by_role('tab', name='事实')).to_be_focused()
    page.keyboard.press('End')
    expect(page.get_by_role('tab', name='Agent')).to_be_focused()
    closer.focus()
    page.keyboard.press('Shift+Tab')
    expect(button('图中定位')).to_be_focused()
    page.keyboard.press('Shift+Tab')
    assert page.evaluate("document.querySelector('.insight-drawer').contains(document.activeElement)")
    page.get_by_role('tabpanel', name='Agent').get_by_role('button', name='模型设置').click()
    expect(button('关闭设置')).to_be_focused()
    page.keyboard.press('Escape')
    expect(page.get_by_role('dialog')).to_have_count(0)
    expect(page.get_by_role('tabpanel', name='Agent').get_by_role('button', name='模型设置')).to_be_focused()
    page.keyboard.press('Escape')
    expect(opener).to_be_focused()
    open_api('alpha')
    expect(closer).to_be_focused()
    page.close()
