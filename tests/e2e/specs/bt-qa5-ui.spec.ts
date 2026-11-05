import { test, expect } from '@playwright/test';

const base = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:18416';
test.use({ serviceWorkers: 'block', launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH } });
for (const [restore, market, symbol] of [['query', 'kr', '005930'], ['session', 'us', 'AAPL']]) {
  test(`QA5 ${restore}: restore ${market} is read-only, user edits save`, async ({ page }) => {
    const posts: string[][] = [];
    const job = `qa5-${market}`;
    await page.route('**/*', async route => {
      const url = new URL(route.request().url());
      if (url.origin !== base) return route.abort();
      if (!url.pathname.includes('/api/')) return route.continue();
      const p = url.pathname;
      let json: unknown = {};
      if (p.endsWith('/workspace/backtester/stocks')) {
        if (route.request().method() === 'POST') posts.push(route.request().postDataJSON().entries.map((s: {code: string}) => s.code));
        json = { status: 'success', data: { entries: [] } };
      } else if (route.request().method() !== 'GET') return route.abort();
      else if (p.endsWith('/strategies')) json = { strategies: [] };
      else if (p.endsWith('/backtest/jobs')) json = { success: true, data: [] };
      else if (p.includes('/symbols/status')) json = { needs_update: false };
      else if (p.includes('/symbols/')) json = { code: p.split('/').pop(), name: p.split('/').pop() };
      else if (p.endsWith('/confirmed-end-date')) json = { data: { end_date: '2024-08-30' } };
      else if (p.endsWith('/status')) json = { success: true, data: { state: 'completed' } };
      else if (p.endsWith('/result')) json = { success: true, data: {
        run_id: job, strategy_name: '예시 전략', start_date: '2024-05-01', end_date: '2024-08-30', interval: '1d',
        initial_capital: 100, net_profit: 0, net_profit_percent: 0,
        assumptions: { market, venue: market === 'kr' ? 'krx' : 'us', session: market === 'kr' ? 'J' : 'regular', symbols: [symbol] },
        metrics: { basic: {}, risk: {}, greeks: {}, volatility: {}, benchmark: {}, trading: {}, other: {} },
        equity_curve: {}, trades: [], trades_count: 0,
      } };
      return route.fulfill({ json });
    });
    // A legacy cache must also remain read-only until the user edits.
    await page.addInitScript(({ restore, job }) => {
      localStorage.setItem('kis_backtester_stocks', JSON.stringify([{ code: 'MSFT', name: 'Microsoft' }]));
      if (restore === 'session') sessionStorage.setItem('backtest:active-job:v1', JSON.stringify({ jobId: job, savedAt: Date.now() }));
    }, { restore, job });
    await page.goto(`${base}/backtest/backtest${restore === 'query' ? `?run=${job}` : ''}`);
    await expect(page.getByTestId('backtest-result-header')).toContainText('예시 전략');
    await expect(page.getByRole('button', { name: `${symbol} 제거`, exact: true })).toBeVisible();
    await page.waitForTimeout(250);
    expect(posts).toEqual([]);
    await page.getByRole('button', { name: `${symbol} 제거`, exact: true }).click();
    await expect.poll(() => posts.length).toBe(1);
    expect(posts[0]).not.toContain(symbol);
    await page.getByTestId(`backtest-quick-stock-${symbol}`).click();
    await expect.poll(() => posts.length).toBe(2);
    expect(posts[1]).toContain(symbol);
  });
}
