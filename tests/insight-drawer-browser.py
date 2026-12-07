import os
from playwright.sync_api import expect, sync_playwright

base_url = os.environ.get('MINDTRAIL_INSIGHT_TEST_URL', 'http://127.0.0.1:4188')

with sync_playwright() as p:
    browser = p.chromium.launch(channel='msedge', headless=True, args=['--disable-background-networking'])
    page = browser.new_page()
    page.goto(f'{base_url}/tests/insight-harness.html')
    button = lambda name: page.get_by_role('button', name=name, exact=True)
    assert page.get_by_text('代码变更（暂不可用）').count() == 1
    assert page.get_by_text('源码（暂不可用）').count() == 1
    for prefix, handler, password in [(5, 0, 0), (6, 1, 0), (7, 1, 1)]:
        button(f'prefix {prefix}').click()
        assert button('src/auth/login.ts').count() == handler
        assert button('src/auth/password.ts').count() == password
    button('原话').focus()
    page.keyboard.press('Enter')
    assert page.locator('output').inner_text() == 'reveal:quote:auth:3'
    button('代码变更').click()
    assert page.locator('output').inner_text() == 'reveal:diff:login-diff'
    button('源码').click()
    assert page.get_by_text('随包材料 · src/auth/login.ts · 第 42 行').count() == 1
    assert 'await findUserByEmail(email)' in page.locator('pre').inner_text()
    button('src/auth/password.ts').focus()
    page.keyboard.press('Enter')
    assert page.locator('output').inner_text() == 'locate:password'
    button('handler node').click()
    assert page.get_by_text('事实清单').count() == 1
    assert page.get_by_text('上下游关系').count() == 1
    button('invalid node').click()
    assert page.get_by_text('节点尚不可用').count() == 1
    button('关闭解读').click()
    assert page.locator('output').inner_text() == 'close'

    page.set_viewport_size({'width': 800, 'height': 750})
    page.goto(f'{base_url}/tests/insight-harness.html?real')
    root = page.get_by_role('textbox', name='本地工作区', exact=False)
    question = page.get_by_role('textbox', name='想了解什么', exact=False)
    expect(root).to_be_visible()
    page.keyboard.press('Tab')
    expect(root).to_be_focused()
    root.fill(r'C:\work\repo')
    page.keyboard.press('Tab')
    expect(question).to_be_focused()
    question.fill('接口如何返回用户？')
    button('准备解读').click()
    expect(page.get_by_text('发送预览')).to_be_visible()
    page.get_by_text('src/auth/login.ts:12–13', exact=True).click()
    expect(page.locator('details[open] code').filter(has_text='const user = await findUser(email)')).to_be_visible()
    page.locator('#commit-event').evaluate('(button) => button.click()')
    expect(page.get_by_text('已有新事件。', exact=False)).to_be_visible()
    button('发送并生成').click()
    expect(page.get_by_text('返回查到的用户。')).to_be_visible()
    page.get_by_text('src/auth/login.ts:12–13', exact=True).click()
    expect(page.locator('details[open] code').filter(has_text='return user')).to_be_visible()
    button('用最新证据重新解读').click()
    expect(page.get_by_text('事件前缀 #5', exact=False)).to_be_visible()
    browser.close()
    print('InsightDrawer Edge interaction checks passed')
