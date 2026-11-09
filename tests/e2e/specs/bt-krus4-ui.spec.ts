import { expect, test } from '@playwright/test';
import path from 'node:path';

const gateway = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:18484';
const before = process.env.BT_KRUS4_PHASE === 'before';
const json = (body: unknown) => ({ contentType: 'application/json', body: JSON.stringify(body) });
const names: Record<string, string> = { '005930': '삼성전자', '000660': 'SK하이닉스', '035720': '카카오', '005380': '현대차', '051910': 'LG화학', '035420': 'NAVER', AAPL: '애플', MSFT: '마이크로소프트', NVDA: '엔비디아', AMZN: '아마존', GOOGL: '알파벳', TSLA: '테슬라' };

test.use({ serviceWorkers: 'block', colorScheme: 'light', launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH } });
test('KRUS4 시장 전환·빠른 선택·거래소별 확정 종료일', async ({ page }, info) => {
  const shots = process.env.BT_KRUS4_SHOTS ?? info.outputDir;
  const dates: URL[] = [];
  const statuses: string[] = [];
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== gateway) return route.abort('blockedbyclient');
    if (!url.pathname.includes('/api/')) return route.continue();
    const api = url.pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (api === '/api/strategies') return route.fulfill(json({ strategies: [] }));
    if (api === '/api/workspace/backtester/stocks') return route.fulfill(json({ status: 'success', data: { entries: [] } }));
    if (api === '/api/candles/provider-bad-rows/summary') return route.fulfill(json({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 }));
    if (api === '/api/symbols/status') {
      statuses.push(url.searchParams.get('market') ?? 'kr');
      return route.fulfill(json({ total_count: 6, needs_update: false }));
    }
    if (api.endsWith('/search')) {
      const q = url.searchParams.get('q') ?? '';
      return route.fulfill(json({ items: Object.entries(names).filter(([code, name]) => code.includes(q) || name.includes(q)).map(([code, name]) => ({ code, name, exchange: /^[0-9]/.test(code) ? 'kospi' : 'nasdaq' })) }));
    }
    if (api.startsWith('/api/symbols/')) {
      const code = api.split('/').at(-1)!;
      return route.fulfill(json({ data: { code, name: names[code], exchange: /^[0-9]/.test(code) ? 'kospi' : 'nasdaq' } }));
    }
    if (api === '/api/backtest/confirmed-end-date') {
      dates.push(url);
      return route.fulfill(json({ data: { end_date: url.searchParams.get('venue') === 'nxt' ? null : '2024-08-30' } }));
    }
    return route.fulfill({ ...json({ error: 'offline_unavailable' }), status: 503 });
  });
  await page.goto(`${gateway}/backtest/backtest`);
  await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'light'));
  await page.getByTestId('backtest-quick-stock-005930').click();
  await page.locator('input[type=date]').last().scrollIntoViewIfNeeded();
  await expect(page.locator('input[type=date]').last()).toHaveValue('2024-08-30');
  await page.screenshot({ path: path.join(shots, `${info.project.name}-kr.png`) });
  if (!before) {
    for (const venue of ['nxt', 'unified', 'krx']) {
      await page.locator('#backtest-venue').selectOption(venue);
      await expect.poll(() => dates.at(-1)?.searchParams.get('venue')).toBe(venue);
      await expect(page.locator('input[type=date]').last()).toHaveValue(venue === 'nxt' ? '' : '2024-08-30');
    }
  }
  await page.locator('#backtest-market').selectOption('us');
  if (before) {
    await page.getByTestId('backtest-stock-search-input').fill('AAPL');
    await page.locator('.ds-backtest-stock-result').filter({ hasText: '애플' }).click();
  } else {
    await page.getByTestId('backtest-quick-stock-AAPL').click();
    await expect(page.getByTestId('backtest-quick-stock-MSFT')).toBeVisible();
    await expect(page.locator('input[type=date]').last()).toHaveValue('2024-08-30');
    expect(statuses).toContain('us');
    expect(dates.at(-1)?.searchParams.get('market')).toBe('us');
    expect(dates.at(-1)?.searchParams.get('venue')).toBe('us');
  }
  await page.locator('input[type=date]').last().scrollIntoViewIfNeeded();
  await page.screenshot({ path: path.join(shots, `${info.project.name}-us.png`) });
  if (!before) {
    await page.locator('input[type=date]').last().fill('2024-08-15');
    await page.getByTestId('backtest-quick-stock-MSFT').click();
    await expect(page.locator('input[type=date]').last()).toHaveValue('2024-08-15');
    await page.locator('#backtest-market').selectOption('kr');
    // 국내 선택(005930)은 시장을 오가도 복원되고, 선택된 종목은 빠른 선택 목록에서 빠진다.
    await expect(page.getByRole('button', { name: '삼성전자 제거' })).toBeVisible();
    await expect(page.getByTestId('backtest-quick-stock-005930')).toHaveCount(0);
    await expect(page.getByTestId('backtest-quick-stock-000660')).toBeVisible();
    await expect(page.getByTestId('backtest-quick-stock-AAPL')).toHaveCount(0);
  }
});
