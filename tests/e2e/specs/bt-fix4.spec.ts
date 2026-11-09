import { expect, test, type Page } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
const gateway = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:13005';
const shots = process.env.BT_FIX4_SHOTS;
const json = (body: unknown) => ({ contentType: 'application/json', body: JSON.stringify(body) });
test.use({ serviceWorkers: 'block', launchOptions: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH } : {} });
const job = 'lean-fix4';
const result = {
  run_id: job, strategy_id: 'sma_crossover', strategy_name: '비용 확인 전략', start_date: '2024-05-01', end_date: '2024-08-30', interval: '1d',
  initial_capital: 100000000, final_capital: 102900000, net_profit: 2900000, net_profit_percent: 2.9,
  assumptions: { symbols: ['005930'], market: 'kr', venue: 'krx', session: 'J', broker: 'kiwoom', slippage: 0 },
  metrics: {
    basic: { total_return: 2.9, annual_return: 12, max_drawdown: 1, start_equity: 100000000, end_equity: 102900000 },
    risk: { sharpe_ratio: 1, sortino_ratio: 1, calmar_ratio: 1, probabilistic_sharpe: 50 }, greeks: { alpha: 0, beta: 1 },
    volatility: { annual_std_dev: 0.1, annual_variance: 0.01 }, benchmark: { information_ratio: 0, tracking_error: 0.0514, treynor_ratio: 0 },
    trading: { total_orders: 0, win_rate: 0, loss_rate: 0, avg_win: 0, avg_loss: 0, profit_loss_ratio: 0, profit_factor: 0, expectancy: 0 },
    other: { total_fees: 0, portfolio_turnover: 0, estimated_capacity: 0, drawdown_recovery: 0 },
  },
  equity_curve: { '2024-05-01': 100000000, '2024-08-30': 102900000 }, benchmark_curve: { '2024-05-01':0,'2024-08-30':1 },
  trades_count: 1, trades: [{ symbol: '005930', direction: 'Buy', quantity: 10, price: 70000, time: '2024-05-01' }], membership_mode: 'off', membership_evidence: [],
};
async function offline(page: Page) {
  await page.route('**/api/**', r => r.fulfill({ ...json({ error: 'offline_unavailable' }), status: 503 }));
  await page.route('**/api/strategies', r => r.fulfill(json({ strategies: [] })));
  await page.route('**/api/symbols/status', r => r.fulfill(json({ total_count: 1, needs_update: false })));
  await page.route('**/api/symbols/005930', r => r.fulfill(json({ code:'005930',name:'삼성전자' })));
  await page.route('**/api/symbols/search?**', r => r.fulfill(json({ items:[{code:'005930',name:'삼성전자'}] })));
  await page.route('**/api/workspace/backtester/stocks', r => r.fulfill(json({ status:'success',data:{entries:[]} })));
  await page.route('**/api/backtest/confirmed-end-date?**', r => r.fulfill(json({ data:{end_date:'2024-08-30'} })));
}
async function photo(page: Page, name: string) {
  if (shots) { const project = test.info().project.name; const target=path.join(shots,project); fs.mkdirSync(target,{recursive:true}); await page.screenshot({path:path.join(target,`${name}.png`), fullPage:false}); }
}
for (const restore of ['query','session']) test(`F4-1 ${restore} 복원 뒤 마지막 종목 제거`, async ({page}) => {
  await offline(page);
  let release!: () => void;
  const gate = new Promise<void>(r => release=r);
  await page.route(`**/api/backtest/${job}/status`,async r => { await gate; await r.fulfill(json({success:true,data:{state:'completed'}})); });
  await page.route(`**/api/backtest/${job}/result`,r => r.fulfill(json({success:true,data:result})));
  if (restore==='session') await page.addInitScript(job => sessionStorage.setItem('backtest:active-job:v1',JSON.stringify({jobId:job,savedAt:Date.now()})),job);
  await page.route('**/api/workspace/backtester/stocks',r=>r.fulfill(json({status:'success',data:{entries:[{code:'005930',name:'삼성전자'}]}})));
  await page.goto(`${gateway}/backtest/backtest${restore==='query'?`?run=${job}`:''}`);
  await expect(page.getByText('선택 종목 모두에 확정 근거가 있는 마지막 봉 날짜입니다.',{exact:false})).toBeVisible();
  release();
  await expect(page.getByText('비용 확인 전략',{exact:true}).first()).toBeVisible();
  await page.getByRole('button',{name:'삼성전자 제거',exact:true}).click();
  await page.locator('.ds-hint[role=status]').evaluate(el=>el.scrollIntoView({block:'center'}));
  await photo(page,`date-${restore}`);
  await expect(page.getByText('종목 선택 후 마지막 확정 봉 날짜를 확인합니다.',{exact:true})).toBeVisible();
  await expect(page.locator('input[type="date"]').last()).toHaveValue('');
});

test('F4-2 과거 비용 미기록과 새 실제 LEAN 결과 표시',async ({page}) => {
  await offline(page);
  let data: unknown=process.env.BT_FIX4_LEGACY_RESULT ? JSON.parse(fs.readFileSync(process.env.BT_FIX4_LEGACY_RESULT,'utf8')).data : result;
  await page.route('**/api/backtest/*/status',r=>r.fulfill(json({success:true,data:{state:'completed'}})));
  await page.route('**/api/backtest/*/result',r=>r.fulfill(json({success:true,data})));
  await page.goto(`${gateway}/backtest/backtest?run=${job}`);
  const label=page.getByText('총 수수료·세금',{exact:true});
  await label.scrollIntoViewIfNeeded(); await photo(page,'fees-legacy');
  await expect(label.locator('..')).toContainText('당시 비용 미기록');
  if (process.env.BT_FIX4_REAL_RESULT) {
    data=JSON.parse(fs.readFileSync(process.env.BT_FIX4_REAL_RESULT,'utf8'));
    await page.reload();
    await label.scrollIntoViewIfNeeded(); await photo(page,'fees-real-lean');
    await expect(label.locator('..')).toContainText((data as any).metrics.other.total_fees.toLocaleString('ko-KR'));
  }
});

test('F4-3 명시 엔진이 run_id 접두보다 우선한다',async ({page}) => {
  await offline(page);
  await page.route(`**/api/backtest/${job}/status`,r=>r.fulfill(json({success:true,data:{state:'completed'}})));
  await page.route(`**/api/backtest/${job}/result`,r=>r.fulfill(json({success:true,data:{...result,engine:'rust',metrics:{...result.metrics,benchmark:{...result.metrics.benchmark,tracking_error:5.14}}}})));
  await page.goto(`${gateway}/backtest/backtest?run=${job}`);
  // 엔진 출처 문구는 화면에서 제거됐다 — 명시 엔진(rust)의 지표가 표시되고 옛 문구가 없어야 한다.
  await page.getByText('추적 오차',{exact:true}).scrollIntoViewIfNeeded();
  await photo(page,'engine');
  await expect(page.getByText('국내 단일 전략 엔진',{exact:true})).toHaveCount(0);
  await expect(page.getByText('시장·복합 전략 엔진',{exact:true})).toHaveCount(0);
  await expect(page.getByText('추적 오차',{exact:true}).locator('..')).toContainText('5.14%');
});

test('F4-4 수신 등록 실패 뒤 같은 작업 복구 순서를 안내한다',async ({page}) => {
  await offline(page);
  const coord={venue:'krx',period:'W',code:'005930',start:'20240506',target:'20240826'};
  const run={run_id:'fix4-reset',coordinate_count:1,applying:false,inspection_result:'complete',application_result:'complete',settled_count:1,unsettled_count:0,unreceived_count:1,artifact_sha256:'a'.repeat(64),coordinates:['candle-store/krx/W/005930.csv'],target_coordinates:[coord]};
  let paused=true; let registrationFailed=false;
  await page.route('**/api/system/ops/candle-ingestion/collectors/status',r=>r.fulfill(json({paused,drained:paused,maintenance:false,observed_at:new Date().toISOString()})));
  await page.route('**/api/system/ops/candle-ingestion/period-reset/status',r=>r.fulfill(json({runs:[run]})));
  await page.route('**/api/system/ops/candle-ingestion/period-reset/fix4-reset',r=>r.fulfill(json(run)));
  await page.route('**/api/system/ops/challenges',r=>r.fulfill(json({challenge_id:'local-only',expires_at:'2099-01-01T00:00:00Z'})));
  await page.route('**/api/system/ops/candle-ingestion/collectors/resume',r=> {paused=false;return r.fulfill(json({paused:false,drained:false,maintenance:false,observed_at:new Date().toISOString()}));});
  await page.route('**/api/candles/ingestion/registrations',r=>{ registrationFailed=true; return r.fulfill({...json({error:'fixture_registration_failed'}),status:503}); });
  await page.goto(`${gateway}/backtest/markets/candle-reimport`);
  await page.getByLabel('재적재 봉 주기').selectOption('W');
  await page.getByLabel('재적재 운영자 토큰').fill('synthetic-local-only');
  await page.getByRole('button',{name:'열기',exact:true}).click();
  await expect(page.getByText('초기화 완료 · 수신 미완료',{exact:true})).toBeVisible();
  await page.getByText('3. 진행과 결과',{exact:true}).scrollIntoViewIfNeeded();
  await photo(page,'reimport-guidance');
  for (const checkbox of await page.getByRole('checkbox').all()) await checkbox.check();
  await page.getByRole('button',{name:'고정 범위 수신 시작…',exact:true}).click();
  await page.getByRole('button',{name:'확인하고 실행',exact:true}).click();
  await expect.poll(()=>registrationFailed).toBe(true);
  await page.getByText('수집 허용 중',{exact:true}).scrollIntoViewIfNeeded();
  await photo(page,'reimport-failure');
  await expect(page.getByRole('status')).toContainText('수집이 이미 허용되었을 수 있습니다');
  await page.getByText('중단·실패 뒤 다시 시작하는 순서',{exact:true}).scrollIntoViewIfNeeded();
  await photo(page,'reimport-recovery');
});
