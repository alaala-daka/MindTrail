import os

from playwright.sync_api import expect, sync_playwright
from insight_drawer_acceptance import verify_real_drawer


base_url = os.environ.get('MINDTRAIL_INSIGHT_TEST_URL', 'http://127.0.0.1:4188')

with sync_playwright() as p:
    browser = p.chromium.launch(channel='msedge', headless=True)
    verify_real_drawer(browser, base_url)

    page = browser.new_page()
    page.goto(f'{base_url}/tests/connection-harness.html')
    expect(page.get_by_text('本地网关可用')).to_be_visible()
    page.get_by_role('button', name='复制配置', exact=False).click()
    expect(page.get_by_text('配置已复制。')).to_be_visible()
    page.get_by_role('button', name='检查剪贴板', exact=True).click()
    copied = page.locator('output').inner_text()
    assert '[mcp_servers.mindtrail]' in copied and 'mindtrail-producer.exe' in copied and 'token' not in copied.lower()
    page.get_by_role('button', name='模拟复制失败', exact=True).click()
    page.get_by_role('button', name='复制配置', exact=False).click()
    expect(page.get_by_text('复制失败，请手动选择配置文本。')).to_be_visible()
    page.get_by_role('button', name='本机自检', exact=False).click()
    expect(page.get_by_text('本机自检通过。', exact=False)).to_be_visible()
    page.get_by_text('上报说明', exact=True).click()
    expect(page.get_by_text('trace_workspace', exact=False)).to_be_visible()
    page.close()

    page = browser.new_page()
    page.goto(f'{base_url}/tests/connection-harness.html?missing=1')
    expect(page.get_by_text('连接程序未随本版本安装或路径不可用。')).to_be_visible()
    expect(page.get_by_role('button', name='复制配置', exact=False)).to_be_disabled()
    page.get_by_role('button', name='本机自检', exact=False).click()
    expect(page.get_by_text('本机自检未通过。', exact=False)).to_be_visible()
    page.close()

    page = browser.new_page(viewport={'width': 1440, 'height': 900})
    page.goto(f'{base_url}/tests/welcome-harness.html')
    page.get_by_role('button', name='真实合成任务', exact=True).click()
    expect(page.locator('.topbar-title .badge')).to_have_text('真实任务')
    page.get_by_role('button', name='连接与任务', exact=True).click()
    page.get_by_role('button', name='打开演示', exact=True).click()
    expect(page.locator('.topbar-title .badge')).to_have_text('内置样例')
    assert '真实合成任务' not in page.locator('.topbar-title').inner_text()
    page.close()
    browser.close()
print('productization browser checks passed')
