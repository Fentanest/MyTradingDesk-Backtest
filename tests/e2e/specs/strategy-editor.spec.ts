import { test, expect } from '../support/n13-offline';
import { createHash } from 'node:crypto';

const base = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:18445';
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
test.use({ actionTimeout: 10_000, launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }, colorScheme: 'light' });

function extractMultipartField(raw: string, name: string): string {
  const re = new RegExp(`name="${name}"(?:;[^\\r\\n]*)?\\r\\n(?:[^\\r\\n]+\\r\\n)*\\r\\n([\\s\\S]*?)\\r\\n--`);
  return raw.match(re)?.[1] ?? '';
}

test('통합 /backtest 워크벤치: 전략 트리·괄호 조건·타점 도크·실전 옵션 숨김·첫 화면 404 없음·해시 보존·저장', async ({ page }) => {
  const documents = new Map<string, string>();
  const myStrategyYamlRequests: string[] = [];
  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-12-20' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    }
    if (api === '/api/strategies') return reply({ strategies: [...documents.keys()].map((id) => ({ id, name: id })) });
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const yaml = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({
        success: true,
        data: {
          valid: true,
          source_hash: sha(yaml),
          context_hash: sha(ctx),
          document: { valid: true },
          execution: { target: 'rust', status: 'supported' },
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET' && id === 'my_strategy') {
        myStrategyYamlRequests.push(api);
        return reply({ success: false, message: 'not found' }, 404);
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON();
        documents.set(id, body.yaml_content);
      } else if (req.method() === 'DELETE') {
        documents.delete(id);
        return reply({ success: true, data: { id, deleted: true } });
      }
      const yaml = documents.get(id) ?? '';
      return reply({ success: true, data: { id, storage_id: id, name: id, yaml, source_sha256: sha(yaml), readonly: false, template: false } });
    }
    return route.fallback();
  });

  // /backtest/strategies redirects to /backtest/backtest?tab=design with editor visible and zero my_strategy 404
  await page.goto(`${base}/backtest/strategies`);
  await expect(page).toHaveURL(/\/backtest\/backtest\?tab=design$/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(page.getByTestId('strategy-flow-editor')).toHaveAttribute('data-product-mode', 'backtest');
  await expect(page.getByTestId('toggle-live-options').locator('input')).not.toBeChecked();
  await expect(page.getByRole('link', { name: /실매매/ })).toHaveCount(0);
  await expect(page.locator('[data-testid="backtest-input-error"]')).toHaveCount(0);
  expect(myStrategyYamlRequests).toHaveLength(0);

  await expect(page.getByTestId('workbench-tab-design')).toBeVisible();
  await expect(page.getByTestId('workbench-tab-results')).toBeVisible();
  await expect(page.getByTestId('workbench-tab-trades')).toBeVisible();
  await expect(page.getByRole('tab', { name: '상단 전폭' })).toBeVisible();
  await expect(page.getByRole('tab', { name: '우측 분할' })).toBeVisible();
  await expect(page.getByRole('tab', { name: '접기' })).toBeVisible();

  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect.poll(() => documents.size).toBe(1);

  // /backtest/strategies#backtest-trades preserves hash and activates trades tab
  await page.goto(`${base}/backtest/strategies#backtest-trades`);
  await expect(page).toHaveURL(/\/backtest\/backtest\?tab=trades#backtest-trades|\/backtest\/backtest\?tab=design#backtest-trades/);
  await expect(page.getByTestId('workbench-tab-trades')).toHaveAttribute('aria-selected', 'true');
});

test('저장 충돌(409)·저장 실패(503)·실행 거부 YAML·미저장 3버튼 모달·실행 주기/매개변수 전달', async ({ page }) => {
  const strategyA = `version: "1.2"
metadata:
  name: 전략 A
  description: 테스트
  tags: []
strategy:
  id: strat_a
  category: trend
  builder_mode: stage_builder
  params:
    fast_period:
      type: int
      default: 5
      min: 2
      max: 20
      step: 1
      runtime_input: true
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: "$fast_period", source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 5m
`;
  const strategyB = strategyA.replace('전략 A', '전략 B').replace('strat_a', 'strat_b').replace('5m', '1d');
  const docs = new Map<string, string>([
    ['strat_a', strategyA],
    ['strat_b', strategyB],
  ]);
  let putMode: 'ok' | 'conflict' | 'error' = 'conflict';
  let executionMode: 'supported' | 'unsupported' = 'unsupported';
  const validateModes: string[] = [];
  const checkRequests: Array<{ interval?: string; param_overrides?: Record<string, unknown> }> = [];

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-12-20' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [
          { id: 'strat_a', name: '전략 A' },
          { id: 'strat_b', name: '전략 B' },
        ],
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/backtest/check') {
      const payload = req.postDataJSON() as { interval?: string; param_overrides?: Record<string, unknown> };
      checkRequests.push(payload);
      return reply({
        source_hash: '',
        context_hash: '',
        document: { valid: true },
        execution: { target: 'rust', status: 'supported' },
      });
    }
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const mode = extractMultipartField(body, 'validation_mode');
      validateModes.push(mode);
      const yaml = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({
        success: true,
        data: {
          source_hash: sha(yaml),
          context_hash: sha(ctx),
          document: { valid: true },
          execution:
            executionMode === 'unsupported'
              ? {
                  target: 'rust',
                  status: 'unsupported',
                  first_error: {
                    code: 'LIVE_ONLY_TRIGGER',
                    path: 'strategy.graph.entrypoints',
                    message: '실시간 트리거는 과거 봉으로 실행할 수 없습니다.',
                  },
                }
              : { target: 'rust', status: 'supported' },
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'PUT') {
        if (putMode === 'conflict') {
          return reply({ success: false, message: '다른 창에서 수정되었습니다. (409 충돌)' }, 409);
        }
        if (putMode === 'error') {
          return reply({ success: false, message: '서버 저장소 일시 오류 (503)' }, 503);
        }
        const body = req.postDataJSON();
        docs.set(id, body.yaml_content);
      }
      const yaml = docs.get(id) ?? '';
      return reply({
        success: true,
        data: { id, storage_id: id, name: id === 'strat_a' ? '전략 A' : '전략 B', yaml, source_sha256: sha(yaml), readonly: false, template: false },
      });
    }
    return route.fallback();
  });

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_a&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  // BT editor must validate in execution mode and surface unsupported execution message in status bar
  await expect.poll(() => validateModes.includes('execution')).toBe(true);
  await expect(page.getByText('검증 통과')).toHaveCount(0);
  await expect(
    page.getByTestId('strategy-intent-summary').getByRole('status'),
  ).toContainText('실시간 트리거는 과거 봉으로 실행할 수 없습니다.');

  // Verify strategy timeframe (5m) synced and param_overrides.fast_period=9 passed to /api/backtest/check
  await page.getByRole('button', { name: /매개변수·비용/ }).click();
  await page.getByLabel('단기 이동평균 기간').fill('9');
  await expect
    .poll(() =>
      checkRequests.some(
        (r) => r.interval === '5m' && r.param_overrides?.fast_period === 9,
      ),
    )
    .toBe(true);
  // Close settings popover
  await page.keyboard.press('Escape');

  // Save 409 conflict & 503 error must stay visible in alerts
  executionMode = 'supported';
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByRole('alert').filter({ hasText: '409' })).toBeVisible();
  putMode = 'error';
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByRole('alert').filter({ hasText: '503' })).toBeVisible();

  // Edit strategy name to make dirty -> switching strategy opens 3-button unsaved-changes dialog
  const nameInput = page.getByLabel('전략 이름');
  await nameInput.fill('전략 A 수정');
  await page.getByTestId('strategy-quick-switcher').selectOption('strat_b');
  const dirtyDialog = page.getByTestId('unsaved-changes-dialog');
  await expect(dirtyDialog).toBeVisible();
  await expect(dirtyDialog.getByRole('button', { name: '계속 편집' })).toBeVisible();
  await expect(dirtyDialog.getByRole('button', { name: '저장하지 않고 이동' })).toBeVisible();
  await expect(dirtyDialog.getByRole('button', { name: '저장 후 이동' })).toBeVisible();
  await dirtyDialog.getByRole('button', { name: '계속 편집' }).click();
  await expect(dirtyDialog).toBeHidden();
  await expect(nameInput).toHaveValue('전략 A 수정');

  // Verify strategy timeframe (5m) synced to Run Bar interval selector
  await page.getByRole('button', { name: /기간/ }).click();
  await expect(page.locator('#backtest-interval')).toHaveValue('5m');
});

test('R4: 미저장 수정 후 실행·시작 전략 2회 연속 실행 시 보이지 않는 모달 차단 없음 및 ?run= 복원 시 설정·결과 유지', async ({ page }) => {
  const strategy5m = `version: "1.2"
metadata:
  name: 분봉 저장 전략
  description: R4 회귀 테스트
  tags: []
strategy:
  id: strat_5m
  category: trend
  builder_mode: stage_builder
  params:
    fast_period:
      type: int
      default: 5
      min: 2
      max: 20
      step: 1
      runtime_input: true
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: "$fast_period", source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 5m
`;
  const inlineStrategy5m = strategy5m
    .replace('분봉 저장 전략', '인라인 분봉 전략')
    .replace('strat_5m', 'inline_5m');

  const docs = new Map<string, string>([['strat_5m', strategy5m]]);
  let runSeq = 0;
  const runPayloads: Array<{ yaml_content?: string; strategy_id?: string; interval?: string }> = [];
  const checkPayloads: Array<{ interval?: string; param_overrides?: Record<string, unknown>; parameter_grid?: Record<string, unknown> }> = [];

  const makeResult = (
    runId: string,
    opts: {
      strategyId: string;
      strategyName: string;
      interval: string;
      yamlContent?: string;
      paramOverrides?: Record<string, unknown>;
      parameterGrid?: Record<string, Array<number | string | boolean>>;
    },
  ) => ({
    run_id: runId,
    strategy_id: opts.strategyId,
    strategy_name: opts.strategyName,
    start_date: '2026-01-02',
    end_date: '2026-06-30',
    interval: opts.interval,
    initial_capital: 10_000_000,
    final_equity: 10_500_000,
    net_profit: 500_000,
    net_profit_percent: 5.0,
    trades_count: 1,
    win_rate: 100,
    metrics: {
      basic: {
        total_return: 5.0,
        annual_return: 10.0,
        max_drawdown: -2.0,
        start_equity: 10_000_000,
        end_equity: 10_500_000,
      },
      risk: {
        sharpe_ratio: 1.5,
        sortino_ratio: 2.0,
        calmar_ratio: 2.5,
        probabilistic_sharpe: 0.9,
      },
      greeks: { alpha: null, beta: null },
      volatility: { annual_std_dev: 0.12, annual_variance: 0.0144 },
      benchmark: { information_ratio: null, tracking_error: null, treynor_ratio: null },
      trading: {
        total_orders: 2,
        win_rate: 100,
        loss_rate: 0,
        avg_win: 5.0,
        avg_loss: 0,
        profit_loss_ratio: 2.0,
        profit_factor: 2.0,
        expectancy: 5.0,
        avg_holding_bars: 10,
        avg_holding_days: 14,
      },
      other: {
        total_fees: 1500,
        portfolio_turnover: 0.5,
        estimated_capacity: 1_000_000_000,
        drawdown_recovery: 0,
      },
    },
    equity_curve: { '2026-01-02': 10_000_000, '2026-06-30': 10_500_000 },
    trades: [
      {
        symbol: '005930',
        direction: 'Buy',
        quantity: 10,
        price: 70000,
        time: '2026-02-02',
        fee: 105,
        profit: 35000,
        profit_percent: 5.0,
      },
    ],
    assumptions: {
      market: 'kr',
      venue: 'krx',
      broker: 'kis_bankis',
      symbols: ['005930'],
      commission_rate: 0.00015,
      tax_rate: 0.0018,
      slippage: 0.0005,
      fill_model: 'candle_close',
    },
    input_settings: {
      strategy_id: opts.strategyId,
      ...(opts.yamlContent ? { yaml_content: opts.yamlContent } : {}),
      symbols: ['005930'],
      broker: 'kis_bankis',
      commission_rate: 0.00015,
      tax_rate: 0.0018,
      slippage: 0.0005,
      fill_model: 'candle_close',
      param_overrides: opts.paramOverrides ?? {},
      ...(opts.parameterGrid ? { parameter_grid: opts.parameterGrid } : {}),
    },
  });

  const storedResults = new Map<string, ReturnType<typeof makeResult>>([
    [
      'job_saved_restore',
      makeResult('job_saved_restore', {
        strategyId: 'strat_5m',
        strategyName: '분봉 저장 전략',
        interval: '1d',
        paramOverrides: { fast_period: 9 },
        parameterGrid: { fast_period: [5, 9, 13] },
      }),
    ],
    [
      'job_inline_restore',
      makeResult('job_inline_restore', {
        strategyId: 'custom_yaml',
        strategyName: '인라인 분봉 전략',
        interval: '1d',
        yamlContent: inlineStrategy5m,
        paramOverrides: { fast_period: 9 },
        parameterGrid: { fast_period: [5, 9] },
      }),
    ],
  ]);

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [
          {
            id: 'strat_5m',
            name: '분봉 저장 전략',
            params: { fast_period: { type: 'int', default: 5, min: 2, max: 20, step: 1, label: '단기 이동평균 기간' } },
          },
        ],
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const yaml = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({
        success: true,
        data: {
          valid: true,
          source_hash: sha(yaml),
          context_hash: sha(ctx),
          document: { valid: true },
          execution: { target: 'rust', status: 'supported' },
        },
      });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as {
        yaml_content?: string;
        strategy_id?: string;
        interval?: string;
        param_overrides?: Record<string, unknown>;
        parameter_grid?: Record<string, unknown>;
      };
      checkPayloads.push(payload);
      const yamlForHash = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({
        data: {
          source_hash: sha(yamlForHash),
          context_hash: sha(rawBody),
          document: { valid: true },
          execution: { target: 'rust', status: 'supported' },
        },
      });
    }
    if (api === '/api/backtest/run') {
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string; interval?: string };
      runPayloads.push(payload);
      const jobId = `job_run_${++runSeq}`;
      storedResults.set(
        jobId,
        makeResult(jobId, {
          strategyId: payload.strategy_id ?? 'custom_yaml',
          strategyName: payload.strategy_id === 'strat_5m' ? '분봉 저장 전략' : '골든크로스 전략',
          interval: payload.interval ?? '1d',
          yamlContent: payload.yaml_content,
        }),
      );
      return reply({ success: true, job_id: jobId });
    }
    if (/^\/api\/backtest\/[^/]+\/status$/.test(api)) {
      const jobId = api.split('/')[3];
      return reply({ success: true, data: { job_id: jobId, state: 'completed', progress: 100 } });
    }
    if (/^\/api\/backtest\/[^/]+\/result$/.test(api)) {
      const jobId = api.split('/')[3];
      return reply({ success: true, data: storedResults.get(jobId) });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      const yaml = docs.get(id) ?? '';
      return reply({
        success: true,
        data: { id, storage_id: id, name: '분봉 저장 전략', yaml, source_sha256: sha(yaml), readonly: false, template: false },
      });
    }
    return route.fallback();
  });

  // Scenario 1: Modify saved strategy (dirty === true) -> run -> complete on Results tab -> switch to Design & Trades without Escape
  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_5m&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const nameInput = page.getByLabel('전략 이름');
  await expect(nameInput).toHaveValue('분봉 저장 전략');
  await nameInput.fill('분봉 저장 전략 미저장 수정본');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  await page.getByTestId('backtest-run-button').click();
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  // Tabs must be immediately clickable without pressing Escape
  await page.getByTestId('workbench-tab-trades').click();
  await expect(page.getByTestId('workbench-tab-trades')).toHaveAttribute('aria-selected', 'true');
  await page.getByTestId('workbench-tab-design').click();
  await expect(page.getByTestId('workbench-tab-design')).toHaveAttribute('aria-selected', 'true');
  await expect(nameInput).toHaveValue('분봉 저장 전략 미저장 수정본');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  // Scenario 2: Run starter strategy twice consecutively without editing -> no unsaved-changes-dialog, tabs remain clickable
  await page.evaluate(() => sessionStorage.clear());
  await page.goto(`${base}/backtest/backtest?tab=design&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await page.getByTestId('backtest-run-button').click();
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(3);
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await page.getByTestId('workbench-tab-design').click();
  await expect(page.getByTestId('workbench-tab-design')).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // Scenario 3a: ?run=job_saved_restore (1d, param_overrides={fast_period:9}, parameter_grid on 5m saved strategy)
  checkPayloads.length = 0;
  await page.evaluate(() => sessionStorage.clear());
  await page.goto(`${base}/backtest/backtest?run=job_saved_restore`);
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await expect
    .poll(() =>
      checkPayloads.some(
        (r) =>
          r.interval === '1d' &&
          r.param_overrides?.fast_period === 9 &&
          Boolean(r.parameter_grid),
      ),
    )
    .toBe(true);
  // Wait briefly for editor async load & ensure interval/params/grid/expanded result are NOT clobbered
  await page.waitForTimeout(400);
  await expect(page.getByText(/이전 실행 결과 보기/)).toHaveCount(0);
  await page.getByRole('button', { name: /^기간/ }).click();
  await expect(page.locator('#backtest-interval')).toHaveValue('1d');
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: /매개변수·비용/ }).click();
  await expect(page.getByLabel('단기 이동평균 기간')).toHaveValue('9');
  const latestSavedCheck = checkPayloads.at(-1);
  expect(latestSavedCheck?.interval).toBe('1d');
  expect(latestSavedCheck?.param_overrides?.fast_period).toBe(9);
  expect(latestSavedCheck?.parameter_grid).toEqual({ fast_period: [5, 9, 13] });

  // Scenario 3b: ?run=job_inline_restore (1d, param_overrides={fast_period:9}, parameter_grid on 5m inline strategy)
  checkPayloads.length = 0;
  await page.evaluate(() => sessionStorage.clear());
  await page.goto(`${base}/backtest/backtest?run=job_inline_restore`);
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await expect
    .poll(() =>
      checkPayloads.some(
        (r) =>
          r.interval === '1d' &&
          r.param_overrides?.fast_period === 9 &&
          Boolean(r.parameter_grid),
      ),
    )
    .toBe(true);
  await page.waitForTimeout(400);
  await expect(page.getByText(/이전 실행 결과 보기/)).toHaveCount(0);
  const latestInlineCheck = checkPayloads.at(-1);
  expect(latestInlineCheck?.interval).toBe('1d');
  expect(latestInlineCheck?.param_overrides?.fast_period).toBe(9);
  expect(latestInlineCheck?.parameter_grid).toEqual({ fast_period: [5, 9] });
});

test('R5: R4-MAJOR-1 (가·나·다·라) 이전 실행 복원 원자성·저장 시 설정 유지·모달 중앙/글꼴(R4-MINOR-3) 및 R4-MAJOR-2 HH:MM 저장', async ({ page }) => {
  test.setTimeout(90_000);
  const stratA = `version: "1.2"
metadata:
  name: 전략 A
  description: R5 전략 A
  tags: []
strategy:
  id: strat_a
  category: trend
  builder_mode: stage_builder
  params:
    fast_period:
      type: int
      default: 5
      min: 2
      max: 20
      step: 1
      runtime_input: true
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: "$fast_period", source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 5m
`;
  const stratB = stratA
    .replace('전략 A', '전략 B')
    .replace('R5 전략 A', 'R5 전략 B')
    .replace('strat_a', 'strat_b')
    .replace('value: 100', 'value: 200');
  const inline5m = stratA
    .replace('전략 A', '인라인 분봉 전략')
    .replace('strat_a', 'inline_r5_5m');

  const docs = new Map<string, string>([
    ['strat_a', stratA],
    ['strat_b', stratB],
  ]);
  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  const runPayloads: Array<{ strategy_id?: string; yaml_content?: string; interval?: string; param_overrides?: Record<string, unknown>; parameter_grid?: Record<string, unknown> }> = [];
  const checkPayloads: Array<{ interval?: string; param_overrides?: Record<string, unknown>; parameter_grid?: Record<string, unknown> }> = [];
  let runSeq = 0;

  const makeRes = (
    runId: string,
    opts: {
      strategyId: string;
      strategyName: string;
      interval: string;
      yamlContent?: string;
      paramOverrides?: Record<string, unknown>;
      parameterGrid?: Record<string, Array<number | string | boolean>>;
    },
  ) => ({
    run_id: runId,
    strategy_id: opts.strategyId,
    strategy_name: opts.strategyName,
    start_date: '2026-01-02',
    end_date: '2026-06-30',
    interval: opts.interval,
    initial_capital: 10_000_000,
    final_equity: 10_500_000,
    net_profit: 500_000,
    net_profit_percent: 5.0,
    trades_count: 1,
    win_rate: 100,
    metrics: {
      basic: { total_return: 5.0, annual_return: 10.0, max_drawdown: -2.0, start_equity: 10_000_000, end_equity: 10_500_000 },
      risk: { sharpe_ratio: 1.5, sortino_ratio: 2.0, calmar_ratio: 2.5, probabilistic_sharpe: 0.9 },
      greeks: { alpha: null, beta: null },
      volatility: { annual_std_dev: 0.12, annual_variance: 0.0144 },
      benchmark: { information_ratio: null, tracking_error: null, treynor_ratio: null },
      trading: { total_orders: 2, win_rate: 100, loss_rate: 0, avg_win: 5.0, avg_loss: 0, profit_loss_ratio: 2.0, profit_factor: 2.0, expectancy: 5.0, avg_holding_bars: 10, avg_holding_days: 14 },
      other: { total_fees: 1500, portfolio_turnover: 0.5, estimated_capacity: 1_000_000_000, drawdown_recovery: 0 },
    },
    equity_curve: { '2026-01-02': 10_000_000, '2026-06-30': 10_500_000 },
    trades: [{ symbol: '005930', direction: 'Buy', quantity: 10, price: 70000, time: '2026-02-02', fee: 105, profit: 35000, profit_percent: 5.0 }],
    assumptions: { market: 'kr', venue: 'krx', broker: 'kis_bankis', symbols: ['005930'], commission_rate: 0.00015, tax_rate: 0.0018, slippage: 0.0005, fill_model: 'candle_close' },
    input_settings: {
      strategy_id: opts.strategyId,
      ...(opts.yamlContent ? { yaml_content: opts.yamlContent } : {}),
      symbols: ['005930'],
      broker: 'kis_bankis',
      commission_rate: 0.00015,
      tax_rate: 0.0018,
      slippage: 0.0005,
      fill_model: 'candle_close',
      param_overrides: opts.paramOverrides ?? {},
      ...(opts.parameterGrid ? { parameter_grid: opts.parameterGrid } : {}),
    },
  });

  const storedResults = new Map<string, ReturnType<typeof makeRes>>([
    ['job_a', makeRes('job_a', { strategyId: 'strat_a', strategyName: '전략 A', interval: '1d', paramOverrides: { fast_period: 7 } })],
    ['job_b', makeRes('job_b', { strategyId: 'strat_b', strategyName: '전략 B', interval: '1d', paramOverrides: { fast_period: 11 }, parameterGrid: { fast_period: [5, 11] } })],
    ['job_inline', makeRes('job_inline', { strategyId: 'custom_yaml', strategyName: '인라인 분봉 전략', interval: '1d', yamlContent: inline5m, paramOverrides: { fast_period: 9 }, parameterGrid: { fast_period: [5, 9] } })],
  ]);

  const recentJobsList = [
    { job_id: 'job_a', state: 'completed', progress: 100, result_available: true, strategy_name: '전략 A', symbols: ['005930'], start_date: '2026-01-02', end_date: '2026-06-30', created_at: '2026-12-29T10:00:00Z' },
    { job_id: 'job_b', state: 'completed', progress: 100, result_available: true, strategy_name: '전략 B', symbols: ['005930'], start_date: '2026-01-02', end_date: '2026-06-30', created_at: '2026-12-29T09:00:00Z' },
    { job_id: 'job_inline', state: 'completed', progress: 100, result_available: true, strategy_name: '인라인 분봉 전략', symbols: ['005930'], start_date: '2026-01-02', end_date: '2026-06-30', created_at: '2026-12-29T08:00:00Z' },
  ];

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({ status: 'success', candles: [], indicators: [], signals: [], meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] } });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.keys()].map((id) => ({
          id,
          name: id === 'strat_a' ? '전략 A' : id === 'strat_b' ? '전략 B' : id,
          params: { fast_period: { type: 'int', default: 5, min: 2, max: 20, step: 1, label: '단기 이동평균 기간' } },
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: recentJobsList });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const yaml = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(yaml), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string; interval?: string; param_overrides?: Record<string, unknown>; parameter_grid?: Record<string, unknown> };
      checkPayloads.push(payload);
      const yamlForHash = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(yamlForHash), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/run') {
      const payload = req.postDataJSON() as { strategy_id?: string; yaml_content?: string; interval?: string; param_overrides?: Record<string, unknown>; parameter_grid?: Record<string, unknown> };
      runPayloads.push(payload);
      const jobId = `job_r5_${++runSeq}`;
      storedResults.set(jobId, makeRes(jobId, { strategyId: payload.strategy_id ?? 'custom_yaml', strategyName: payload.strategy_id ?? '인라인', interval: payload.interval ?? '1d', yamlContent: payload.yaml_content }));
      return reply({ success: true, job_id: jobId });
    }
    if (/^\/api\/backtest\/[^/]+\/status$/.test(api)) {
      const jobId = api.split('/')[3];
      return reply({ success: true, data: { job_id: jobId, state: 'completed', progress: 100 } });
    }
    if (/^\/api\/backtest\/[^/]+\/result$/.test(api)) {
      const jobId = api.split('/')[3];
      return reply({ success: true, data: storedResults.get(jobId) });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string };
        // Enforce schema $defs/hhmm pattern strictly in mock just like BT Rust engine!
        const hhmmMatches = [...body.yaml_content.matchAll(/(?:force_exit_at_hhmm|allow_entry_after_hhmm|allow_entry_before_hhmm):\s*([^\n]+)/g)];
        for (const m of hhmmMatches) {
          const val = m[1].trim().replace(/^["']|["']$/g, '');
          if (!/^(?:[01][0-9]|2[0-3]):[0-5][0-9]$/.test(val)) {
            putLog.push({ id, yaml: body.yaml_content, status: 422 });
            return reply({ success: false, error_code: 'STRATEGY_DOCUMENT_INVALID', message: '시각 항목은 HH:MM(예: 15:15) 형식으로 입력하거나 비워 주세요.' }, 422);
          }
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        return reply({ success: true, data: { id, storage_id: id, name: id === 'strat_a' ? '전략 A' : id === 'strat_b' ? '전략 B' : id, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
      const yaml = docs.get(id) ?? '';
      return reply({ success: true, data: { id, storage_id: id, name: id === 'strat_a' ? '전략 A' : id === 'strat_b' ? '전략 B' : id, yaml, source_sha256: sha(yaml), readonly: false, template: false } });
    }
    return route.fallback();
  });

  const openRecentJob = async (label: string) => {
    await page.getByTestId('backtest-run-bar').getByRole('button', { name: /이전 실행/ }).click();
    const item = page.locator('#backtest-history-popover .se-bt-history-item').filter({ hasText: label }).first();
    await item.getByRole('button', { name: '결과 보기', exact: true }).click();
  };

  // --- Case (가): Open saved A (> 100), edit condition to > 555 (dirty), open A's past run ---
  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_a&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(page.getByLabel('전략 이름')).toHaveValue('전략 A');
  const entrySection = page.locator('section[aria-label="신규 진입 판정"]');
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('100');
  await entrySection.getByRole('button', { name: '수정', exact: true }).first().click();
  await entrySection.getByPlaceholder('숫자 / $값').fill('555');
  await entrySection.getByRole('button', { name: '완료', exact: true }).click();
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('555');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  await openRecentJob('전략 A');
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');
  await expect(dirtyDlg).toBeVisible();
  // R4-MINOR-3: centered dialog & Pretendard font
  const box = await dirtyDlg.boundingBox();
  expect(box).not.toBeNull();
  const vp = page.viewportSize()!;
  expect(box!.x).toBeGreaterThanOrEqual(8);
  expect(Math.abs(box!.x + box!.width / 2 - vp.width / 2)).toBeLessThanOrEqual(8);
  expect(box!.y).toBeGreaterThan(50);
  const fontFamily = await dirtyDlg.evaluate((el) => getComputedStyle(el).fontFamily);
  expect(fontFamily).toContain('Pretendard');

  // Click 「계속 편집」 -> editor stays > 555 & Run sends inline > 555
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('555');
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(1);
  expect(runPayloads[0].strategy_id).toBeUndefined();
  expect(runPayloads[0].yaml_content).toContain('555');

  // Retry opening A's past run -> click 「저장하지 않고 이동」 -> editor reloads > 100 & Run sends A (> 100)
  await openRecentJob('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await page.getByTestId('workbench-tab-design').click();
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('100');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(2);
  expect(runPayloads[1].strategy_id).toBe('strat_a');
  expect(runPayloads[1].yaml_content).toContain('100');
  expect(runPayloads[1].yaml_content).not.toContain('555');

  // --- Case (나): Open A, switch to B via strategy-quick-switcher (clean), open A's past run -> switches back to A & Run sends A ---
  await page.getByTestId('workbench-tab-design').click();
  await page.getByTestId('strategy-quick-switcher').selectOption('strat_b');
  await expect(page.getByLabel('전략 이름')).toHaveValue('전략 B');
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('200');
  await openRecentJob('전략 A');
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await page.getByTestId('workbench-tab-design').click();
  await expect(page.getByLabel('전략 이름')).toHaveValue('전략 A');
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('100');
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(3);
  expect(runPayloads[2].strategy_id).toBe('strat_a');
  expect(runPayloads[2].yaml_content).toContain('100');

  // --- Case (다): Edit A (> 555, dirty), open B's past run, click 「계속 편집」 -> stays A (> 555), URL has no ?run=job_b, capital edit collapses result ---
  await page.getByTestId('workbench-tab-design').click();
  await entrySection.getByRole('button', { name: '수정', exact: true }).first().click();
  await entrySection.getByPlaceholder('숫자 / $값').fill('555');
  await entrySection.getByRole('button', { name: '완료', exact: true }).click();
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('555');
  await openRecentJob('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  expect(page.url()).not.toContain('run=job_b');
  await expect(page.getByLabel('전략 이름')).toHaveValue('전략 A');
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('555');
  // Editing initial capital must collapse existing result on Results tab
  await page.getByTestId('workbench-tab-results').click();
  await page.getByRole('button', { name: /매개변수·비용/ }).click();
  await page.getByRole('button', { name: '5천만원', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: /이전 실행 결과 보기/ })).toBeVisible();
  // Running must send inline > 555 (NOT B!)
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(4);
  expect(runPayloads[3].strategy_id).toBeUndefined();
  expect(runPayloads[3].yaml_content).toContain('555');
  expect(runPayloads[3].yaml_content).not.toContain('strat_b');

  // --- Case (라)-1: Restore inline 1d run (param_overrides + parameter_grid) on 5m strategy -> click [저장] -> preserves 1d, param_overrides & parameter_grid ---
  await openRecentJob('인라인 분봉 전략');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await page.getByTestId('workbench-tab-design').click();
  await expect(page.getByLabel('전략 이름')).toHaveValue('인라인 분봉 전략');
  checkPayloads.length = 0;
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect.poll(() => putLog.length).toBe(1);
  expect(putLog[0].status).toBe(200);
  await page.waitForTimeout(300);
  await page.getByRole('button', { name: /^기간/ }).click();
  await expect(page.locator('#backtest-interval')).toHaveValue('1d');
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: /매개변수·비용/ }).click();
  await expect(page.getByLabel('단기 이동평균 기간')).toHaveValue('9');
  await page.keyboard.press('Escape');
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(5);
  expect(runPayloads[4].interval).toBe('1d');
  expect(runPayloads[4].param_overrides?.fast_period).toBe(9);
  expect(runPayloads[4].parameter_grid).toEqual({ fast_period: [5, 9] });

  // --- Case (라)-2: Dirty new draft -> open B's past run -> click 「저장 후 이동」 -> B opens with B's param_overrides, parameter_grid, and 1d interval intact ---
  await page.getByTestId('workbench-tab-design').click();
  await page.getByTestId('strategy-flow-editor').getByRole('button', { name: /새 전략 \/ 템플릿/ }).click();
  await page.getByRole('button', { name: /단기선이 장기선을 넘으면 매수/ }).click();
  await page.getByLabel('전략 이름').fill('미저장 새 초안');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  await openRecentJob('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장 후 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect.poll(() => putLog.length).toBe(2);
  await page.getByTestId('workbench-tab-design').click();
  await expect(page.getByLabel('전략 이름')).toHaveValue('전략 B');
  await page.waitForTimeout(300);
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(6);
  expect(runPayloads[5].strategy_id).toBe('strat_b');
  expect(runPayloads[5].interval).toBe('1d');
  expect(runPayloads[5].param_overrides?.fast_period).toBe(11);
  expect(runPayloads[5].parameter_grid).toEqual({ fast_period: [5, 11] });

  // --- R4-MAJOR-2: Enter 1515 / 0905 / 1500 -> blur -> save (200 OK with HH:MM) -> clear force_exit_at_hhmm with maxBars=5 -> save (200 OK, key omitted) ---
  await page.getByTestId('workbench-tab-design').click();
  const protSection = page.locator('section[aria-label="상시 보호 규칙"]');
  await protSection.getByRole('button', { name: /시간 청산/ }).click();
  await protSection.getByLabel('시간 청산 사용').check();
  await protSection.getByLabel('최대 보유 봉 수').fill('5');
  const forceExitInput = protSection.getByLabel('강제 청산 시각 (HH:MM)');
  await forceExitInput.fill('1515');
  await forceExitInput.blur();
  await expect(forceExitInput).toHaveValue('15:15');

  await protSection.getByRole('button', { name: /진입 허용 시간/ }).click();
  await protSection.getByLabel('진입 시간 제한').check();
  const startInput = protSection.getByLabel('시작 (HH:MM)');
  const endInput = protSection.getByLabel('종료 (HH:MM)');
  await startInput.fill('0905');
  await startInput.blur();
  await expect(startInput).toHaveValue('09:05');
  await endInput.fill('1500');
  await endInput.blur();
  await expect(endInput).toHaveValue('15:00');

  const putsBeforeHhmm = putLog.length;
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect.poll(() => putLog.length).toBe(putsBeforeHhmm + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toMatch(/force_exit_at_hhmm:\s*['"]?15:15['"]?/);
  expect(putLog.at(-1)?.yaml).toMatch(/allow_entry_after_hhmm:\s*['"]?09:05['"]?/);
  expect(putLog.at(-1)?.yaml).toMatch(/allow_entry_before_hhmm:\s*['"]?15:00['"]?/);

  // Clear force_exit_at_hhmm to "" with maxBars=5 -> save -> 200 OK & key omitted
  await protSection.getByRole('button', { name: /시간 청산/ }).click();
  await protSection.getByLabel('강제 청산 시각 (HH:MM)').fill('');
  await protSection.getByLabel('강제 청산 시각 (HH:MM)').blur();
  const putsBeforeClear = putLog.length;
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect.poll(() => putLog.length).toBe(putsBeforeClear + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).not.toContain('force_exit_at_hhmm');
  expect(putLog.at(-1)?.yaml).toContain('max_bars: 5');
});

test('R6-BLOCKING-1 (BT): 조건 값 한 글자씩 입력 시 화면 깨짐 없음·한국어 안내·저장/실행 차단 및 복구', async ({ page }) => {
  const docs = new Map<string, string>();
  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-12-20' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    }
    if (api === '/api/strategies') return reply({ strategies: [...docs.keys()].map((id) => ({ id, name: id })) });
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string };
      return reply({
        data: {
          source_hash: sha(payload.yaml_content ?? ''),
          context_hash: sha(rawBody),
          document: { valid: true },
          execution: { target: 'rust', status: 'supported' },
        },
      });
    }
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const yaml = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({
        success: true,
        data: {
          valid: true,
          source_hash: sha(yaml),
          context_hash: sha(ctx),
          document: { valid: true },
          execution: { target: 'rust', status: 'supported' },
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string };
        docs.set(id, body.yaml_content);
      }
      const yaml = docs.get(id) ?? '';
      return reply({ success: true, data: { id, storage_id: id, name: id, yaml, source_sha256: sha(yaml), readonly: false, template: false } });
    }
    return route.fallback();
  });

  const clearAndType = async (locator: import('@playwright/test').Locator, text: string) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
    for (const ch of text) {
      await page.keyboard.type(ch);
    }
  };

  await page.goto(`${base}/backtest/backtest?tab=design&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();

  const entrySection = page.locator('section[aria-label="신규 진입 판정"]');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const runBtn = page.getByTestId('backtest-run-button');
  const buildErrBanner = page.getByTestId('strategy-build-error');

  await entrySection.getByRole('button', { name: '수정', exact: true }).first().click();

  // 1) between: lower 30, upper cleared -> type '7' (invalid) -> type '0' (valid 30~70)
  await entrySection.getByRole('button', { name: '사이', exact: true }).click();
  const lowInput = entrySection.getByPlaceholder('숫자 / $값').nth(0);
  const highInput = entrySection.getByPlaceholder('숫자 / $값').nth(1);
  await clearAndType(lowInput, '30');
  await highInput.click();
  await highInput.press('ControlOrMeta+a');
  await highInput.press('Backspace');
  await expect(buildErrBanner).toContainText('하한과 상한');
  await expect(saveBtn).toBeDisabled();
  await expect(runBtn).toBeDisabled();
  await page.keyboard.type('7');
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(buildErrBanner).toContainText('하한은 상한 이하');
  await expect(saveBtn).toBeDisabled();
  await expect(runBtn).toBeDisabled();
  await page.keyboard.type('0');
  await expect(buildErrBanner).toHaveCount(0);
  await expect(highInput).toHaveValue('70');
  await expect(saveBtn).toBeEnabled();
  await expect(runBtn).toBeEnabled();

  // 2) between: lower typed '1', '5', '0' while upper is 100 -> error & disabled -> corrected to '50'
  await clearAndType(highInput, '100');
  await clearAndType(lowInput, '150');
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(buildErrBanner).toContainText('하한은 상한 이하');
  await expect(saveBtn).toBeDisabled();
  await expect(runBtn).toBeDisabled();
  await clearAndType(lowInput, '50');
  await expect(buildErrBanner).toHaveCount(0);
  await expect(saveBtn).toBeEnabled();

  // 3) rising: lookback cleared -> type '1' (invalid) -> type '0' (valid 10)
  await entrySection.getByRole('button', { name: '연속 상승 ↑', exact: true }).click();
  const lookbackInput = entrySection.getByLabel(/연속 봉 수/);
  await lookbackInput.click();
  await lookbackInput.press('ControlOrMeta+a');
  await lookbackInput.press('Backspace');
  await expect(buildErrBanner).toContainText('연속 상승·하락 봉 수');
  await expect(saveBtn).toBeDisabled();
  await page.keyboard.type('1');
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(buildErrBanner).toContainText('연속 상승·하락 봉 수');
  await expect(saveBtn).toBeDisabled();
  await page.keyboard.type('0');
  await expect(buildErrBanner).toHaveCount(0);
  await expect(lookbackInput).toHaveValue('10');
  await expect(saveBtn).toBeEnabled();

  // 4) slopeBars: switch back to '>' -> open advanced -> type '1' then '0' (10)
  await entrySection.getByRole('button', { name: '>', exact: true }).click();
  await entrySection.getByRole('button', { name: /고급 봉 · 지수 · 기울기/ }).click();
  const slopeInput = entrySection.getByLabel(/좌변 기울기/);
  await slopeInput.click();
  await page.keyboard.type('1');
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(buildErrBanner).toContainText('좌변 기울기 봉 수');
  await expect(saveBtn).toBeDisabled();
  await page.keyboard.type('0');
  await expect(buildErrBanner).toHaveCount(0);
  await expect(slopeInput).toHaveValue('10');
  await expect(saveBtn).toBeEnabled();

  // 5) ÷ 나누기 scalar cleared -> type '0', '.', '5' (0.5)
  await entrySection.getByLabel('우변 배수/보정').selectOption('div');
  const scalarInput = entrySection.getByLabel('보정값', { exact: true });
  await scalarInput.click();
  await scalarInput.press('ControlOrMeta+a');
  await scalarInput.press('Backspace');
  await expect(buildErrBanner).toContainText('우변 보정값');
  await expect(saveBtn).toBeDisabled();
  await page.keyboard.type('0');
  await expect(buildErrBanner).toContainText('0을 사용할 수 없습니다');
  await expect(saveBtn).toBeDisabled();
  await page.keyboard.type('.');
  await expect(scalarInput).toHaveValue('0.');
  await expect(buildErrBanner).toContainText('0을 사용할 수 없습니다');
  await page.keyboard.type('5');
  await expect(buildErrBanner).toHaveCount(0);
  await expect(scalarInput).toHaveValue('0.5');
  await expect(saveBtn).toBeEnabled();

  // 6) within_bars: type '0' -> Korean error, [저장] & [실행] disabled -> type '5' -> re-enable & save succeeds
  await entrySection.getByLabel('시간 조건').selectOption('within_bars');
  const temporalInput = entrySection.getByLabel('봉 수 (N)');
  await clearAndType(temporalInput, '0');
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(buildErrBanner).toContainText('시간 조건(연속·이내) 봉 수');
  await expect(saveBtn).toBeDisabled();
  await expect(runBtn).toBeDisabled();
  await clearAndType(temporalInput, '5');
  await expect(buildErrBanner).toHaveCount(0);
  await expect(temporalInput).toHaveValue('5');
  await expect(saveBtn).toBeEnabled();
  await expect(runBtn).toBeEnabled();

  // Save final YAML and verify values persisted
  await saveBtn.click();
  await expect.poll(() => docs.size).toBe(1);
  const [savedYaml] = [...docs.values()];
  expect(savedYaml).toContain('slope_bars: 10');
  expect(savedYaml).toContain('compare_scalar: 0.5');
  expect(savedYaml).toContain('bars: 5');
});

test('R6-MAJOR-1/2 & R6-MINOR-1 (BT): 전략 재선택 7경로·조회 실패 시 결과 표시·템플릿 ID 복원·느린 조회 중 수정 보호', async ({ page }) => {
  const stratA = `version: "1.2"
metadata:
  name: 전략 A
  description: R6 A
  tags: []
strategy:
  id: strat_a
  category: trend
  builder_mode: stage_builder
  params:
    fast_period:
      type: int
      default: 5
      min: 2
      max: 20
      step: 1
      runtime_input: true
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: "$fast_period", source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 5m
`;
  const stratB = stratA.replace('전략 A', '전략 B').replace('strat_a', 'strat_b').replace('value: 100', 'value: 200');
  const templateYaml = stratA
    .replace('전략 A', '급등 돌파 추적 템플릿')
    .replace('strat_a', 'surge_breakout_trailing_1m')
    .replace('value: 100', 'value: 300');

  const docs = new Map<string, string>([
    ['strat_a', stratA],
    ['strat_b', stratB],
  ]);
  const runPayloads: Array<{ strategy_id?: string; yaml_content?: string; interval?: string }> = [];
  const checkPayloads: Array<{ interval?: string; param_overrides?: Record<string, unknown>; parameter_grid?: Record<string, unknown> }> = [];
  let failStrategyId: string | null = null;
  let failStatus = 503;
  let delayStrategyId: string | null = null;
  let runSeq = 0;

  const makeRes = (
    runId: string,
    opts: {
      strategyId: string;
      strategyName: string;
      interval: string;
      paramOverrides?: Record<string, unknown>;
      parameterGrid?: Record<string, Array<number | string | boolean>>;
    },
  ) => ({
    run_id: runId,
    strategy_id: opts.strategyId,
    strategy_name: opts.strategyName,
    start_date: '2026-01-02',
    end_date: '2026-06-30',
    interval: opts.interval,
    initial_capital: 10_000_000,
    final_equity: 10_800_000,
    net_profit: 800_000,
    net_profit_percent: 8.0,
    trades_count: 2,
    win_rate: 100,
    metrics: {
      basic: { total_return: 8.0, annual_return: 16.0, max_drawdown: -1.5, start_equity: 10_000_000, end_equity: 10_800_000 },
      risk: { sharpe_ratio: 1.8, sortino_ratio: 2.2, calmar_ratio: 3.0, probabilistic_sharpe: 0.95 },
      greeks: { alpha: null, beta: null },
      volatility: { annual_std_dev: 0.1, annual_variance: 0.01 },
      benchmark: { information_ratio: null, tracking_error: null, treynor_ratio: null },
      trading: { total_orders: 4, win_rate: 100, loss_rate: 0, avg_win: 4.0, avg_loss: 0, profit_loss_ratio: 2.0, profit_factor: 2.0, expectancy: 4.0, avg_holding_bars: 8, avg_holding_days: 10 },
      other: { total_fees: 2000, portfolio_turnover: 0.4, estimated_capacity: 1_000_000_000, drawdown_recovery: 0 },
    },
    equity_curve: { '2026-01-02': 10_000_000, '2026-06-30': 10_800_000 },
    trades: [{ symbol: '005930', direction: 'Buy', quantity: 10, price: 70000, time: '2026-02-02', fee: 105, profit: 80000, profit_percent: 8.0 }],
    assumptions: { market: 'kr', venue: 'krx', broker: 'kis_bankis', symbols: ['005930'], commission_rate: 0.00015, tax_rate: 0.0018, slippage: 0.0005, fill_model: 'candle_close' },
    input_settings: {
      strategy_id: opts.strategyId,
      yaml_content: null,
      symbols: ['005930'],
      broker: 'kis_bankis',
      commission_rate: 0.00015,
      tax_rate: 0.0018,
      slippage: 0.0005,
      fill_model: 'candle_close',
      param_overrides: opts.paramOverrides ?? {},
      ...(opts.parameterGrid ? { parameter_grid: opts.parameterGrid } : {}),
    },
  });

  const storedResults = new Map<string, ReturnType<typeof makeRes>>([
    ['job_b_past', makeRes('job_b_past', { strategyId: 'strat_b', strategyName: '전략 B', interval: '1d', paramOverrides: { fast_period: 11 } })],
    ['job_deleted_past', makeRes('job_deleted_past', { strategyId: 'deleted_strat_x', strategyName: '삭제된 전략 X', interval: '1d' })],
    [
      'job_legacy_tpl',
      makeRes('job_legacy_tpl', {
        strategyId: 'surge_breakout_trailing_1m',
        strategyName: '급등 돌파 추적 템플릿',
        interval: '1d',
        paramOverrides: { fast_period: 13 },
        parameterGrid: { fast_period: [5, 13] },
      }),
    ],
  ]);

  const recentJobsList = [
    { job_id: 'job_b_past', state: 'completed', progress: 100, result_available: true, strategy_name: '전략 B', symbols: ['005930'], start_date: '2026-01-02', end_date: '2026-06-30', created_at: '2026-12-29T10:00:00Z' },
    { job_id: 'job_deleted_past', state: 'completed', progress: 100, result_available: true, strategy_name: '삭제된 전략 X', symbols: ['005930'], start_date: '2026-01-02', end_date: '2026-06-30', created_at: '2026-12-29T09:00:00Z' },
  ];

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({ status: 'success', candles: [], indicators: [], signals: [], meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] } });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    if (api === '/api/strategies') {
      return reply({
        strategies: [
          ...[...docs.entries()].map(([id, y]) => ({
            id,
            name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
            params: { fast_period: { type: 'int', default: 5, min: 2, max: 20, step: 1, label: '단기 이동평균 기간' } },
          })),
        ],
      });
    }
    if (api === '/api/files/templates') {
      return reply({ success: true, data: [{ id: 'surge_breakout_trailing_1m', name: '급등 돌파 추적 템플릿' }] });
    }
    if (api === '/api/backtest/jobs') return reply({ success: true, data: recentJobsList });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const yaml = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(yaml), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string; interval?: string; param_overrides?: Record<string, unknown>; parameter_grid?: Record<string, unknown> };
      checkPayloads.push(payload);
      const yamlForHash = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? templateYaml : '');
      return reply({ data: { source_hash: sha(yamlForHash), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/run') {
      const payload = req.postDataJSON() as { strategy_id?: string; yaml_content?: string; interval?: string };
      runPayloads.push(payload);
      const jobId = `job_r6_${++runSeq}`;
      storedResults.set(jobId, makeRes(jobId, { strategyId: payload.strategy_id ?? 'custom_yaml', strategyName: payload.strategy_id ?? '인라인', interval: payload.interval ?? '1d' }));
      return reply({ success: true, job_id: jobId });
    }
    if (/^\/api\/backtest\/[^/]+\/status$/.test(api)) {
      const jobId = api.split('/')[3];
      return reply({ success: true, data: { job_id: jobId, state: 'completed', progress: 100 } });
    }
    if (/^\/api\/backtest\/[^/]+\/result$/.test(api)) {
      const jobId = api.split('/')[3];
      return reply({ success: true, data: storedResults.get(jobId) });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET' && id === delayStrategyId) {
        await new Promise((r) => setTimeout(r, 350));
      }
      if (req.method() === 'GET' && id === failStrategyId) {
        return reply({ success: false, message: `전략 조회 오류 (${failStatus})` }, failStatus);
      }
      if (req.method() === 'GET' && id === 'deleted_strat_x') {
        return reply({ success: false, message: '삭제된 전략입니다 (404)' }, 404);
      }
      if (req.method() === 'GET' && id === 'surge_breakout_trailing_1m') {
        return reply({
          success: true,
          data: {
            id: 'surge_breakout_trailing_1m',
            storage_id: 'surge_breakout_trailing_1m',
            name: '급등 돌파 추적 템플릿',
            yaml: templateYaml,
            source_sha256: sha(templateYaml),
            readonly: true,
            template: true,
          },
        });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string };
        docs.set(id, body.yaml_content);
      }
      const yaml = docs.get(id) ?? '';
      const name = yaml.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
      return reply({ success: true, data: { id, storage_id: id, name, yaml, source_sha256: sha(yaml), readonly: false, template: false } });
    }
    return route.fallback();
  });

  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (name: string) => {
    await tree.locator('button.mr-tree-select', { hasText: name }).first().click();
  };
  const openStarter = async () => {
    await tree.getByRole('button', { name: /새 전략 \/ 템플릿/ }).click();
    await page.getByRole('button', { name: /단기선이 장기선을 넘으면 매수/ }).click();
  };
  const openRecent = async (label: string) => {
    await page.getByTestId('backtest-run-bar').getByRole('button', { name: /이전 실행/ }).click();
    const item = page.locator('#backtest-history-popover .se-bt-history-item').filter({ hasText: label }).first();
    await item.getByRole('button', { name: '결과 보기', exact: true }).click();
  };

  await page.goto(`${base}/backtest/backtest?tab=design&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const nameInput = page.getByLabel('전략 이름');
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');

  // --- R5-MAJOR-1 Sequence 1: Sidebar A -> + 새 전략 (starter) -> Sidebar A ---
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  await openStarter();
  await expect(nameInput).toHaveValue('골든크로스 전략');
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // --- R5-MAJOR-1 Sequence 2: Sidebar A -> editor quick-switcher B -> Sidebar A (opens A, NOT B) ---
  await page.getByTestId('strategy-quick-switcher').selectOption('strat_b');
  await expect(nameInput).toHaveValue('전략 B');
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // --- R5-MAJOR-1 Sequence 3: Sidebar A -> quick-switcher B -> modify B -> Sidebar A -> 「저장하지 않고 이동」 ---
  await page.getByTestId('strategy-quick-switcher').selectOption('strat_b');
  await expect(nameInput).toHaveValue('전략 B');
  await nameInput.fill('전략 B 임시 수정');
  await clickSidebar('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 A');

  // --- R5-MAJOR-1 Sequence 4: Sidebar A -> [복제] -> Sidebar A ---
  await page.getByRole('button', { name: '복제', exact: true }).click();
  await expect(nameInput).toHaveValue(/복사본/);
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // --- R5-MAJOR-1 Sequence 5: Run Bar <select> A -> + 새 전략 -> Run Bar <select> A -> click Run ---
  await page.getByTestId('backtest-run-bar').getByRole('button', { name: /^전략/ }).click();
  await page.getByTestId('backtest-strategy-select').selectOption('strat_a');
  await page.keyboard.press('Escape');
  await expect(nameInput).toHaveValue('전략 A');
  await openStarter();
  await expect(nameInput).toHaveValue('골든크로스 전략');
  await page.getByTestId('backtest-run-bar').getByRole('button', { name: /^전략/ }).click();
  await page.getByTestId('backtest-strategy-select').selectOption('strat_a');
  await page.keyboard.press('Escape');
  await expect(nameInput).toHaveValue('전략 A');
  await page.getByTestId('backtest-run-button').click();
  await expect.poll(() => runPayloads.length).toBe(1);
  expect(runPayloads[0].strategy_id).toBe('strat_a');

  // --- R5-MAJOR-1 Sequence 6: Dirty draft -> Sidebar B -> 「계속 편집」 -> edit draft -> Sidebar B again ---
  await page.getByTestId('workbench-tab-design').click();
  await openStarter();
  await nameInput.fill('미저장 초안 1');
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await nameInput.fill('미저장 초안 2');
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');

  // --- R5-MAJOR-1 Sequence 7: Sidebar A -> open B's past run -> Sidebar A ---
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  await openRecent('전략 B');
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // --- Slow-fetch dirty race: delayed strategy fetch while user edits in flight prompts before overwrite ---
  delayStrategyId = 'strat_b';
  await openRecent('전략 B');
  // Edit strategy A while strat_b GET is in flight
  await nameInput.fill('조회 중 수정한 전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('조회 중 수정한 전략 A');
  delayStrategyId = null;

  // Discard dirty edits cleanly back to A before R5-MAJOR-2
  await clickSidebar('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 A');

  // --- R5-MAJOR-2: Strategy fetch 503 via RecentBacktests -> result displayed + role="alert" notice + editor keeps A ---
  failStrategyId = 'strat_b';
  failStatus = 503;
  await openRecent('전략 B');
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByTestId('backtest-result-header')).toContainText('전략 B');
  await expect(page.getByText(/이전 실행 결과 보기/)).toHaveCount(0);
  await expect(page.getByTestId('backtest-restore-strategy-warning')).toBeVisible();
  await expect(page.getByTestId('backtest-restore-strategy-warning')).toHaveAttribute('role', 'alert');
  await expect(page.getByTestId('backtest-restore-strategy-warning')).toContainText('전략 원문을 열지 못했습니다');
  await page.getByTestId('workbench-tab-design').click();
  await expect(nameInput).toHaveValue('전략 A');
  failStrategyId = null;

  // --- R5-MAJOR-2: Deleted strategy (404 without yaml_content) via ?run= reload -> result displayed + role="alert" notice ---
  await page.evaluate(() => sessionStorage.clear());
  await page.goto(`${base}/backtest/backtest?run=job_deleted_past`);
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByTestId('backtest-result-header')).toContainText('삭제된 전략 X');
  await expect(page.getByText(/이전 실행 결과 보기/)).toHaveCount(0);
  await expect(page.getByTestId('backtest-restore-strategy-warning')).toBeVisible();
  await expect(page.getByTestId('backtest-restore-strategy-warning')).toContainText('전략 원문을 열지 못했습니다');

  // --- R5-MINOR-1: Legacy template-ID job restore preserves 1d, param_overrides, parameter_grid & collapses on capital edit ---
  checkPayloads.length = 0;
  await page.evaluate(() => sessionStorage.clear());
  await page.goto(`${base}/backtest/backtest?run=job_legacy_tpl`);
  await expect(page.getByTestId('workbench-tab-results')).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByTestId('backtest-result-header')).toContainText('급등 돌파 추적 템플릿');
  await expect
    .poll(() =>
      checkPayloads.some(
        (r) =>
          r.interval === '1d' &&
          r.param_overrides?.fast_period === 13 &&
          Boolean(r.parameter_grid),
      ),
    )
    .toBe(true);
  await page.waitForTimeout(350);
  await expect(page.getByText(/이전 실행 결과 보기/)).toHaveCount(0);
  const latestTplCheck = checkPayloads.at(-1);
  expect(latestTplCheck?.interval).toBe('1d');
  expect(latestTplCheck?.param_overrides?.fast_period).toBe(13);
  expect(latestTplCheck?.parameter_grid).toEqual({ fast_period: [5, 13] });

  // Changing initial capital afterward must collapse result to "이전 실행 결과 보기"
  await page.getByRole('button', { name: /매개변수·비용/ }).click();
  await page.getByRole('button', { name: '5천만원', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: /이전 실행 결과 보기/ })).toBeVisible();
});

test('R7 (BT): R6-BLOCKING-1 소수/$param/분할매매·R6-MAJOR-1 YAML 반영 미저장·R6-MINOR-1/3 오류 안내·R6-MINOR-2 느린 조회 경합 및 복원 경고 해제', async ({ page }) => {
  test.setTimeout(90_000);
  const stratA = `version: "1.2"
metadata:
  name: 전략 A
  description: R7 A
  tags: []
strategy:
  id: strat_a
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 1d
`;
  const stratB = stratA.replace('전략 A', '전략 B').replace('strat_a', 'strat_b').replace('value: 100', 'value: 200');
  const stratC = stratA.replace('전략 A', '전략 C').replace('strat_a', 'strat_c').replace('value: 100', 'value: 300');
  const stratBadBetween = `version: "1.2"
metadata:
  name: 잘못된 범위 전략
strategy:
  id: strat_bad_between
  builder_mode: stage_builder
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: between
        compare_low: 150
        compare_high: 100
  exit:
    logic: OR
    conditions: []
`;
  const stratEmptyRhs = `version: "1.2"
metadata:
  name: 전략 E 빈우변
strategy:
  id: strat_e
  builder_mode: stage_builder
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: ''
  exit:
    logic: OR
    conditions: []
`;

  const docs = new Map<string, string>([
    ['strat_a', stratA],
    ['strat_b', stratB],
    ['strat_c', stratC],
    ['strat_bad_between', stratBadBetween],
    ['strat_e', stratEmptyRhs],
  ]);
  const putLog: Array<{ id: string; yaml: string; expectedSha: string | null; status: number }> = [];
  let holdGetId: string | null = null;
  let getArrivedId: string | null = null;
  let getResolvedCount = 0;
  let releaseGetResolve: (() => void) | null = null;
  let holdGetPromise: Promise<void> | null = null;
  const armHoldGet = (id: string) => {
    holdGetId = id;
    getArrivedId = null;
    holdGetPromise = new Promise<void>((r) => {
      releaseGetResolve = r;
    });
  };
  const releaseHoldGet = () => {
    releaseGetResolve?.();
    holdGetId = null;
    releaseGetResolve = null;
    holdGetPromise = null;
  };
  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();
  let failStrategyId: string | null = null;

  const makeSimpleResult = (runId: string, strategyId: string, strategyName: string) => ({
    run_id: runId,
    strategy_id: strategyId,
    strategy_name: strategyName,
    start_date: '2026-01-02',
    end_date: '2026-06-30',
    interval: '1d',
    initial_capital: 10_000_000,
    final_equity: 10_500_000,
    net_profit: 500_000,
    net_profit_percent: 5.0,
    trades_count: 1,
    win_rate: 100,
    metrics: {
      basic: { total_return: 5.0, annual_return: 10.0, max_drawdown: -1.0, start_equity: 10_000_000, end_equity: 10_500_000 },
      risk: { sharpe_ratio: 1.5, sortino_ratio: 2.0, calmar_ratio: 2.5, probabilistic_sharpe: 0.9 },
      greeks: { alpha: null, beta: null },
      volatility: { annual_std_dev: 0.1, annual_variance: 0.01 },
      benchmark: { information_ratio: null, tracking_error: null, treynor_ratio: null },
      trading: { total_orders: 2, win_rate: 100, loss_rate: 0, avg_win: 5.0, avg_loss: 0, profit_loss_ratio: 2.0, profit_factor: 2.0, expectancy: 5.0, avg_holding_bars: 5, avg_holding_days: 7 },
      other: { total_fees: 1000, portfolio_turnover: 0.3, estimated_capacity: 1_000_000_000, drawdown_recovery: 0 },
    },
    equity_curve: { '2026-01-02': 10_000_000, '2026-06-30': 10_500_000 },
    trades: [{ symbol: '005930', direction: 'Buy', quantity: 10, price: 70000, time: '2026-02-02', fee: 100, profit: 50000, profit_percent: 5.0 }],
    assumptions: { market: 'kr', venue: 'krx', broker: 'kis_bankis', symbols: ['005930'], commission_rate: 0.00015, tax_rate: 0.0018, slippage: 0.0005, fill_model: 'candle_close' },
    input_settings: { strategy_id: strategyId, yaml_content: null, symbols: ['005930'], broker: 'kis_bankis', commission_rate: 0.00015, tax_rate: 0.0018, slippage: 0.0005, fill_model: 'candle_close', param_overrides: {} },
  });

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({ status: 'success', candles: [], indicators: [], signals: [], meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] } });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') {
      return reply({
        success: true,
        data: [
          { job_id: 'job_r7_fail', state: 'completed', progress: 100, result_available: true, strategy_name: '전략 B', symbols: ['005930'], start_date: '2026-01-02', end_date: '2026-06-30', created_at: '2026-12-29T10:00:00Z' },
        ],
      });
    }
    if (/^\/api\/backtest\/[^/]+\/status$/.test(api)) {
      const jobId = api.split('/')[3];
      return reply({ success: true, data: { job_id: jobId, state: 'completed', progress: 100 } });
    }
    if (api === '/api/backtest/job_r7_fail/result') {
      return reply({ success: true, data: makeSimpleResult('job_r7_fail', 'strat_b', '전략 B') });
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      return reply({ success: true, data: { versions: [] } });
    }
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const yaml = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(yaml), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        const snapYaml = docs.get(id) ?? '';
        const snapName = snapYaml.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        const snapSha = sha(snapYaml);
        if (holdGetId === id && holdGetPromise) {
          getArrivedId = id;
          await waitWithTimeout(holdGetPromise, 8000);
        }
        if (failStrategyId === id) {
          return reply({ success: false, message: '조회 오류 (503)' }, 503);
        }
        getResolvedCount += 1;
        return reply({ success: true, data: { id, storage_id: id, name: snapName, yaml: snapYaml, source_sha256: snapSha, readonly: false, template: false } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        const existing = docs.get(id);
        if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
          putLog.push({ id, yaml: body.yaml_content, expectedSha: body.expected_sha256 ?? null, status: 409 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, expectedSha: body.expected_sha256 ?? null, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  const clearAndType = async (locator: import('@playwright/test').Locator, text: string) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
    for (const ch of text) {
      await page.keyboard.type(ch);
    }
  };

  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (name: string) => {
    await tree.locator('button.mr-tree-select', { hasText: name }).first().click();
  };

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_a&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const nameInput = page.getByLabel('전략 이름');
  await expect(nameInput).toHaveValue('전략 A');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const ingredients = page.locator('section[aria-label="사용 재료"]');

  // --- 1. R6-BLOCKING-1: Bollinger std char-by-char (2.5, 0.02, 25 warning, $bb_std) + trading stageAction value (12.5) ---
  await ingredients.getByRole('button', { name: /지표 추가/ }).click();
  await ingredients.getByLabel('지표 검색').fill('볼린저');
  await ingredients.getByRole('button', { name: '추가', exact: true }).click();
  await ingredients.getByRole('button', { name: /볼린저/ }).first().click();

  const stdInput = ingredients.getByLabel('std', { exact: true });
  await clearAndType(stdInput, '2.5');
  await expect(stdInput).toHaveValue('2.5');
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(1);
  expect(putLog[0].status).toBe(200);
  expect(putLog[0].yaml).toMatch(/std:\s*2\.5\b/);
  expect(putLog[0].yaml).not.toMatch(/std:\s*25\b/);

  await clearAndType(stdInput, '0.02');
  await expect(stdInput).toHaveValue('0.02');
  await expect(ingredients.getByTestId('indicator-param-range-warning')).toBeVisible();
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(2);
  expect(putLog[1].status).toBe(200);
  expect(putLog[1].yaml).toMatch(/std:\s*0\.02\b/);

  await clearAndType(stdInput, '25');
  await expect(ingredients.getByTestId('indicator-param-range-warning')).toContainText('권장 범위');

  // Add runtime param bb_std = 2.5 and bind $bb_std
  await ingredients.getByRole('button', { name: /\$매개변수/ }).click();
  await ingredients.getByLabel('코드명 ($)').fill('bb_std');
  await ingredients.getByLabel('표시 이름').fill('볼린저 배수');
  await ingredients.getByLabel('형식').selectOption('float');
  await ingredients.getByLabel('기본값').fill('2.5');
  await ingredients.getByRole('button', { name: '저장', exact: true }).click();
  await ingredients.getByRole('button', { name: /볼린저/ }).first().click();
  await clearAndType(ingredients.getByLabel('std', { exact: true }), '$bb_std');
  await expect(ingredients.getByLabel('std', { exact: true })).toHaveValue('$bb_std');
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(3);
  expect(putLog[2].yaml).toMatch(/std:\s*['"]?\$bb_std['"]?/);
  await ingredients.getByRole('button', { name: '완료', exact: true }).click();

  // Trading stageAction scale_out value 12.5 typed char-by-char
  const exitSection = page.locator('section[aria-label="보유 중 청산 · 분할매매 판정"]');
  await exitSection.getByRole('button', { name: /\+ 추가매수 · 분할매도/ }).click();
  await exitSection.getByRole('button', { name: '조건 추가', exact: true }).last().click();
  await exitSection.getByLabel('분할매매 행동').selectOption('scale_out');
  const stageValInput = exitSection.getByLabel('값', { exact: true });
  await clearAndType(stageValInput, '12.5');
  await expect(stageValInput).toHaveValue('12.5');
  await exitSection.getByRole('button', { name: '완료', exact: true }).click();
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(4);
  expect(putLog[3].yaml).toMatch(/sizing_value:\s*12\.5\b/);
  expect(putLog[3].yaml).not.toMatch(/sizing_value:\s*125\b/);

  // --- 2. R6-MAJOR-1: Apply edited YAML in YAML dialog -> dirty === true -> switching opens unsaved dialog ---
  docs.set('strat_a', stratA);
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  const yamlTextarea = page.getByLabel('전략 YAML');
  const origYaml = await yamlTextarea.inputValue();
  await yamlTextarea.fill(origYaml.replace('value: 100', 'value: 777'));
  await page.getByRole('button', { name: '흐름도에 반영', exact: true }).click();
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  await clickSidebar('전략 B');
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(page.getByTestId('entry-formula-preview')).toContainText('777');

  // --- 3. R6-MINOR-3 & R6-MINOR-1: Invalid YAML in dialog + malformed saved strategy + empty RHS shows E's own YAML ---
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  // Syntax error
  await yamlTextarea.fill('version: "1.2"\nstrategy:\n  id: [broken');
  await page.getByRole('button', { name: '흐름도에 반영', exact: true }).click();
  await expect(page.getByTestId('yaml-dialog-error')).toContainText('YAML 문법 오류');
  // Missing strategy
  await yamlTextarea.fill('version: "1.2"\nmetadata:\n  name: Missing\n');
  await page.getByRole('button', { name: '흐름도에 반영', exact: true }).click();
  await expect(page.getByTestId('yaml-dialog-error')).toContainText('strategy 섹션');
  // between 150 ~ 100
  await yamlTextarea.fill(stratBadBetween);
  await page.getByRole('button', { name: '흐름도에 반영', exact: true }).click();
  await expect(page.getByTestId('yaml-dialog-error')).toContainText('하한은 상한 이하');
  await expect(page.getByTestId('yaml-dialog-error')).not.toContainText('BETWEEN_BOUNDS_INVALID');
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();

  // Discard dirty edits back to clean A
  await clickSidebar('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // Open malformed saved strategy from sidebar -> Korean error, no raw BETWEEN_BOUNDS_INVALID prefix
  await clickSidebar('잘못된 범위 전략');
  const errAlert = page.getByRole('alert').filter({ hasText: '하한은 상한 이하' });
  await expect(errAlert).toBeVisible();
  await expect(errAlert).not.toContainText('BETWEEN_BOUNDS_INVALID');

  // Open empty RHS strategy E -> YAML dialog shows E's own YAML (NOT A's!) + build-error notice
  await clickSidebar('전략 E 빈우변');
  await expect(page.getByTestId('strategy-build-error')).toBeVisible();
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.getByTestId('yaml-dialog-build-error-notice')).toContainText('마지막 정상 YAML');
  const eYamlShown = await page.getByLabel('전략 YAML').inputValue();
  expect(eYamlShown).toContain('strat_e');
  expect(eYamlShown).not.toContain('strat_a');
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();

  // --- 4. R6-MINOR-2: Slow fetch (Promise barrier) scenarios (1), (2), (3) ---
  await clickSidebar('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 A');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // (1) Re-click A (held slow GET) -> edit A to 555 -> release GET -> 「저장 후 이동」 -> keeps 555 & subsequent save succeeds (no 409)
  armHoldGet('strat_a');
  const entrySection = page.locator('section[aria-label="신규 진입 판정"]');
  await clickSidebar('전략 A');
  await expect.poll(() => getArrivedId).toBe('strat_a');
  await entrySection.getByRole('button', { name: '수정', exact: true }).first().click();
  await entrySection.getByPlaceholder('숫자 / $값').fill('555');
  await entrySection.getByRole('button', { name: '완료', exact: true }).click();
  releaseHoldGet();
  await expect(dirtyDlg).toBeVisible();
  const putsBeforeRaceSave = putLog.length;
  await dirtyDlg.getByRole('button', { name: '저장 후 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect.poll(() => putLog.length).toBe(putsBeforeRaceSave + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('555');
  await expect(entrySection.getByTestId('entry-formula-preview')).toContainText('555');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);
  // Subsequent save must succeed with 200 (no 409 CAS mismatch)
  await nameInput.fill('전략 A 저장후연속저장');
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBeforeRaceSave + 2);
  expect(putLog.at(-1)?.status).toBe(200);

  // (2) Slow B (held GET) -> edit A -> click C -> release B -> 「저장하지 않고 이동」 -> C opens (NOT B)
  const resolvedBefore2 = getResolvedCount;
  armHoldGet('strat_b');
  await clickSidebar('전략 B');
  await expect.poll(() => getArrivedId).toBe('strat_b');
  await nameInput.fill('A 느린조회중 수정');
  await clickSidebar('전략 C');
  await expect(dirtyDlg).toBeVisible();
  releaseHoldGet();
  await expect.poll(() => getResolvedCount).toBe(resolvedBefore2 + 1);
  await page.waitForTimeout(150);
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 C');

  // (3) Slow B (held GET) -> start new starter strategy -> release B -> starter stays open (NOT B)
  const resolvedBefore3 = getResolvedCount;
  armHoldGet('strat_b');
  await clickSidebar('전략 B');
  await expect.poll(() => getArrivedId).toBe('strat_b');
  await tree.getByRole('button', { name: /새 전략 \/ 템플릿/ }).click();
  await page.getByRole('button', { name: /단기선이 장기선을 넘으면 매수/ }).click();
  await expect(nameInput).toHaveValue('골든크로스 전략');
  releaseHoldGet();
  await expect.poll(() => getResolvedCount).toBe(resolvedBefore3 + 1);
  await page.waitForTimeout(150);
  await expect(nameInput).toHaveValue('골든크로스 전략');

  // --- 5. Bonus: restoreStrategyWarning clears when opening another strategy ---
  failStrategyId = 'strat_b';
  await page.getByTestId('backtest-run-bar').getByRole('button', { name: /이전 실행/ }).click();
  await page.locator('#backtest-history-popover .se-bt-history-item').first().getByRole('button', { name: '결과 보기', exact: true }).click();
  await expect(page.getByTestId('backtest-restore-strategy-warning')).toBeVisible();
  failStrategyId = null;
  await clickSidebar('전략 C');
  await expect(page.getByTestId('workbench-tab-results')).toBeVisible();
  await expect(page.getByTestId('backtest-restore-strategy-warning')).toHaveCount(0);
});

test('R8 (BT): R7-MAJOR-1 숫자 초안·의미 차단·R7-MINOR-2 틱 단위 유지·R7-MINOR-1 느린 저장/복제/복원/이력 경합·모달 오류 표시', async ({ page }) => {
  const stratA = `version: "1.2"
metadata:
  name: 전략 A
  description: R8 BT A
  tags: []
strategy:
  id: strat_a
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 1d
`;
  const stratB = stratA
    .replace('전략 A', '전략 B')
    .replace('R8 BT A', 'R8 BT B')
    .replace('strat_a', 'strat_b')
    .replace('value: 100', 'value: 200');
  const stratARestored = stratA.replace('value: 100', 'value: 999');

  const docs = new Map<string, string>([
    ['strat_a', stratA],
    ['strat_b', stratB],
  ]);
  const putLog: Array<{ id: string; yaml: string; expectedSha: string | null; status: number }> = [];
  const deleteLog: string[] = [];
  const putDelayById = new Map<string, number>();
  let duplicateDelayMs = 0;
  let restoreDelayMs = 0;
  const versionsDelayById = new Map<string, number>();
  let failPutId: string | null = null;

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/versions\/[^/]+\/restore$/.test(api)) {
      const parts = api.split('/');
      const id = parts[3];
      if (restoreDelayMs > 0) await new Promise((r) => setTimeout(r, restoreDelayMs));
      docs.set(id, stratARestored);
      return reply({
        success: true,
        data: {
          id,
          storage_id: id,
          name: '전략 A',
          yaml: stratARestored,
          source_sha256: sha(stratARestored),
          readonly: false,
          template: false,
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      const id = api.split('/')[3];
      const ms = versionsDelayById.get(id) ?? 0;
      if (ms > 0) await new Promise((r) => setTimeout(r, ms));
      const versions =
        id === 'strat_a'
          ? [{ version_id: 'v_a_1', saved_at: '2026-12-29 10:00 (A버전)', sha256: 'a'.repeat(64) }]
          : [{ version_id: 'v_b_1', saved_at: '2026-12-29 11:00 (B버전)', sha256: 'b'.repeat(64) }];
      return reply({ success: true, data: { versions } });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        const y = docs.get(id) ?? '';
        const name = y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: y, source_sha256: sha(y), readonly: false, template: false } });
      }
      if (req.method() === 'DELETE') {
        deleteLog.push(id);
        docs.delete(id);
        return reply({ success: true, data: { id, deleted: true } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        const delayMs = id.includes('_copy') ? duplicateDelayMs : (putDelayById.get(id) ?? 0);
        if (delayMs > 0) await new Promise((r) => setTimeout(r, delayMs));
        if (failPutId === id) {
          putLog.push({ id, yaml: body.yaml_content, expectedSha: body.expected_sha256 ?? null, status: 503 });
          return reply({ success: false, message: '모달 저장 오류 확인 (503)' }, 503);
        }
        const existing = docs.get(id);
        if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
          putLog.push({ id, yaml: body.yaml_content, expectedSha: body.expected_sha256 ?? null, status: 409 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, expectedSha: body.expected_sha256 ?? null, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  const clearAndType = async (locator: import('@playwright/test').Locator, text: string) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
    for (const ch of text) {
      await page.keyboard.type(ch);
    }
  };
  const clearOnly = async (locator: import('@playwright/test').Locator) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
  };

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_a&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const nameInput = page.getByLabel('전략 이름');
  await expect(nameInput).toHaveValue('전략 A');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const protSection = page.locator('section[aria-label="상시 보호 규칙"]');
  const entrySection = page.locator('section[aria-label="신규 진입 판정"]');
  const ingredients = page.locator('section[aria-label="사용 재료"]');

  // --- 1. R7-MAJOR-1: Protection numeric fields Backspace-clear + char-by-char typing ---
  // 1a) Stop-loss %: clear -> blocks [저장] & pill shows ?% -> type '2.5' -> value '2.5' (NOT '02.5')
  await protSection.getByRole('button', { name: /^손절/ }).click();
  await protSection.getByLabel('손절 사용').check();
  const slPctInput = protSection.getByLabel('손절 폭 (%)');
  await clearOnly(slPctInput);
  await expect(slPctInput).toHaveValue('');
  await expect(protSection.getByRole('button', { name: /손절 \?%/ })).toBeVisible();
  await expect(saveBtn).toBeDisabled();
  await clearAndType(slPctInput, '2.5');
  await expect(slPctInput).toHaveValue('2.5');
  await expect(saveBtn).toBeEnabled();

  // 1b) Stop-loss ATR: period clear -> '20' (NOT '1420'), multiplier clear -> '2.5' (NOT '22.5')
  await protSection.getByLabel('기준').selectOption('atr');
  const slAtrPeriod = protSection.getByLabel('ATR 기간', { exact: true });
  const slAtrMult = protSection.getByLabel('배수', { exact: true });
  await clearOnly(slAtrMult);
  await expect(slAtrMult).toHaveValue('');
  await expect(saveBtn).toBeDisabled();
  await clearAndType(slAtrPeriod, '20');
  await clearAndType(slAtrMult, '2.5');
  await expect(slAtrPeriod).toHaveValue('20');
  await expect(slAtrMult).toHaveValue('2.5');
  await expect(saveBtn).toBeEnabled();

  // 1c) Trailing-stop ATR: multiplier clear -> '2.5'
  await protSection.getByRole('button', { name: /^고점 추적/ }).click();
  await protSection.getByLabel('고점 추적 사용').check();
  await protSection.getByLabel('기준').selectOption('atr');
  const trAtrMult = protSection.getByLabel('ATR 배수', { exact: true });
  await clearAndType(trAtrMult, '2.5');
  await expect(trAtrMult).toHaveValue('2.5');

  // 1d) Take-profit R-multiple: clear -> '2.5'
  await protSection.getByRole('button', { name: /^익절/ }).click();
  await protSection.getByLabel('익절 사용').check();
  await protSection.getByLabel('기준').selectOption('r_multiple');
  const tpRMult = protSection.getByLabel('목표 R배수', { exact: true });
  await clearAndType(tpRMult, '2.5');
  await expect(tpRMult).toHaveValue('2.5');

  // 1e) Regime-guard: RSI 기간 clear -> '20', 추세 EMA 기간 clear -> '50', and '12.75' keeps '12.75' & blocks [저장]
  await protSection.getByRole('button', { name: /^강세장 판정/ }).click();
  await protSection.getByLabel('강세장 판정 사용').check();
  const rgRsi = protSection.getByLabel('RSI 기간');
  const rgTrend = protSection.getByLabel('추세 EMA 기간');
  await clearAndType(rgRsi, '12.75');
  await expect(rgRsi).toHaveValue('12.75');
  await expect(saveBtn).toBeDisabled();
  await clearAndType(rgRsi, '20');
  await clearAndType(rgTrend, '50');
  await expect(rgRsi).toHaveValue('20');
  await expect(rgTrend).toHaveValue('50');
  await expect(saveBtn).toBeEnabled();

  // 1f) Position sizing clear -> blocks [저장] -> retype '25.5', plus atr_risk ATR 배수 '2.5'
  await entrySection.getByRole('button', { name: /진입 비중 · 수량/ }).click();
  const sizingEditor = page.getByTestId('position-sizing-editor');
  await sizingEditor.getByLabel('비중 · 수량 제한 사용').check();
  const sizingVal = sizingEditor.getByLabel(/^값/);
  await clearOnly(sizingVal);
  await expect(sizingVal).toHaveValue('');
  await expect(saveBtn).toBeDisabled();
  await clearAndType(sizingVal, '25.5');
  await expect(sizingVal).toHaveValue('25.5');
  await expect(saveBtn).toBeEnabled();
  await sizingEditor.getByLabel('계산 기준').selectOption('atr_risk');
  const sizingAtrMult = sizingEditor.getByLabel('ATR 배수');
  await clearAndType(sizingAtrMult, '2.5');
  await expect(sizingAtrMult).toHaveValue('2.5');
  await expect(saveBtn).toBeEnabled();

  // 1g) add_state invalid number shows Korean role="alert" instead of silently adding 0
  await ingredients.getByRole('button', { name: /변수 추가/ }).click();
  await ingredients.getByLabel(/변수명/).fill('bad_num');
  await ingredients.getByLabel('초기값').fill('abc');
  await ingredients.getByRole('button', { name: '변수 추가', exact: true }).last().click();
  await expect(ingredients.getByTestId('state-var-error')).toContainText('숫자 초기값');
  await ingredients.getByRole('button', { name: '닫기', exact: true }).click();

  // 1h) Integer indicator period (SMA period='2.5') shows alert & blocks [저장], then '15' restores save
  await ingredients.locator('.sfe-chip--indicator .sfe-chip-btn').first().click();
  const smaPeriod = ingredients.getByLabel('period', { exact: true });
  await clearAndType(smaPeriod, '2.5');
  await expect(saveBtn).toBeDisabled();
  await clearAndType(smaPeriod, '15');
  await expect(saveBtn).toBeEnabled();
  await ingredients.getByRole('button', { name: '완료', exact: true }).click();

  // --- 2. R7-MINOR-2: Limit order -> 틱 -> Backspace-clear -> unit stays 틱 -> type 3 -> offset_ticks: 3 ---
  await entrySection.getByLabel('진입 주문 유형', { exact: true }).selectOption('limit');
  const unitSelect = entrySection.getByLabel('가격 오프셋 단위', { exact: true });
  const offsetInput = entrySection.getByLabel('가격 오프셋', { exact: true });
  await unitSelect.selectOption('ticks');
  await expect(unitSelect).toHaveValue('ticks');
  await clearAndType(offsetInput, '2.5');
  await expect(offsetInput).toHaveValue('2.5');
  await expect(saveBtn).toBeDisabled();
  await clearOnly(offsetInput);
  await expect(offsetInput).toHaveValue('');
  await expect(unitSelect).toHaveValue('ticks');
  await clearAndType(offsetInput, '3');
  await expect(unitSelect).toHaveValue('ticks');
  await expect(offsetInput).toHaveValue('3');
  await expect(saveBtn).toBeEnabled();

  // Save and verify exact YAML values!
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(1);
  expect(putLog[0].status).toBe(200);
  const savedYaml = putLog[0].yaml;
  expect(savedYaml).toMatch(/atr_period:\s*20\b/);
  expect(savedYaml).toMatch(/atr_multiplier:\s*2\.5\b/);
  expect(savedYaml).not.toMatch(/atr_period:\s*1420\b/);
  expect(savedYaml).not.toMatch(/atr_multiplier:\s*22\.5\b/);
  expect(savedYaml).toMatch(/r_multiple:\s*2\.5\b/);
  expect(savedYaml).toMatch(/rsi_period:\s*20\b/);
  expect(savedYaml).toMatch(/trend_period:\s*50\b/);
  expect(savedYaml).toMatch(/offset_ticks:\s*3\b/);
  expect(savedYaml).not.toContain('offset_pct');

  // --- 3. R7-MINOR-1: Delayed save / duplicate / restoreVersion / listVersions races ---
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (name: string) => {
    await tree.locator('button.mr-tree-select', { hasText: name }).first().click();
  };

  // 3a) A saving (1800ms) -> click B -> 「계속 편집」 keeps [저장] disabled (처리 중…) with 0 extra PUT / 0 409
  putDelayById.set('strat_a', 1800);
  await nameInput.fill('전략 A 저장중 유지');
  const putsBefore3a = putLog.length;
  await saveBtn.click();
  const busySaveBtn = page.getByRole('button', { name: '처리 중…', exact: true });
  await expect(busySaveBtn).toBeDisabled();
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  // Still disabled while A's save is in flight!
  await expect(busySaveBtn).toBeDisabled();
  await expect.poll(() => putLog.length).toBe(putsBefore3a + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  await expect(saveBtn).toBeEnabled();

  // 3b) A saving (800ms) -> click B -> 「저장하지 않고 이동」 -> B stays active/delete target, no 409 when saving B
  await nameInput.fill('전략 A 저장중 이동');
  const putsBefore3b = putLog.length;
  await saveBtn.click();
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');
  // Wait for A's slow save to resolve
  await expect.poll(() => putLog.length).toBe(putsBefore3b + 1);
  await page.waitForTimeout(150);
  await expect(nameInput).toHaveValue('전략 B');
  await expect(page.getByTestId('strategy-quick-switcher')).toContainText('현재: 전략 B');
  // Open Delete confirmation -> must target 전략 B (NOT 전략 A!)
  await page.getByRole('button', { name: '삭제', exact: true }).click();
  await expect(page.locator('dialog[open]')).toContainText('전략 B');
  await page.locator('dialog[open]').getByRole('button', { name: '취소', exact: true }).click();
  // Save B -> must succeed with 200 (not 409)
  putDelayById.delete('strat_a');
  await nameInput.fill('전략 B 정상저장');
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore3b + 2);
  expect(putLog.at(-1)?.id).toBe('strat_b');
  expect(putLog.at(-1)?.status).toBe(200);
  expect(deleteLog).toHaveLength(0);

  // 3c) Bonus: 「저장 후 이동」 503 failure shows dialog-save-error inside open unsaved-changes-dialog
  failPutId = 'strat_b';
  await nameInput.fill('전략 B 모달오류');
  await clickSidebar('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장 후 이동', exact: true }).click();
  await expect(dirtyDlg.getByTestId('dialog-save-error')).toContainText('503');
  failPutId = null;
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 A 저장중 이동');

  // 3d) A duplicating (800ms) -> switch to B & edit B -> after duplicate resolves, B's unsaved edits survive
  duplicateDelayMs = 800;
  const putsBeforeDup = putLog.length;
  await page.getByRole('button', { name: '복제', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B 정상저장');
  await nameInput.fill('전략 B 복제경합 미저장');
  await expect.poll(() => putLog.length).toBe(putsBeforeDup + 1);
  await page.waitForTimeout(150);
  await expect(nameInput).toHaveValue('전략 B 복제경합 미저장');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  duplicateDelayMs = 0;

  // Discard B edits and switch cleanly to A
  await clickSidebar('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 A 저장중 이동');

  // 3e) A listVersions (900ms) -> close -> open B -> B YAML · 이력 shows B's versions even after A finishes
  versionsDelayById.set('strat_a', 900);
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B 정상저장');
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.locator('dialog[open]')).toContainText('B버전');
  await page.waitForTimeout(1050);
  await expect(page.locator('dialog[open]')).toContainText('B버전');
  await expect(page.locator('dialog[open]')).not.toContainText('A버전');
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  versionsDelayById.delete('strat_a');

  // 3f) A restoreVersion (800ms) -> close dialog -> open B & edit B -> after restore resolves, B's edits survive
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A 저장중 이동');
  restoreDelayMs = 800;
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.locator('dialog[open]')).toContainText('A버전');
  await page.locator('dialog[open]').getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B 정상저장');
  await nameInput.fill('전략 B 복원경합 미저장');
  await page.waitForTimeout(950);
  await expect(nameInput).toHaveValue('전략 B 복원경합 미저장');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  restoreDelayMs = 0;
});

test('R9 (BT): R8-MINOR-1 비동기 경합/실패 안내·R8-MINOR-2 숨긴 % 전환·R8-MINOR-3 기본크기 .nan 차단·R8-MINOR-4 꺼진 시간규칙·참고 항목', async ({ page }) => {
  test.setTimeout(90_000);
  const stratA = `version: "1.2"
metadata:
  name: 전략 A
  description: R9 BT A
  tags: []
strategy:
  id: strat_a
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: true
    percent: 5
watch_bot:
  signal_timeframe: 1d
`;
  const stratB = stratA
    .replace('전략 A', '전략 B')
    .replace('R9 BT A', 'R9 BT B')
    .replace('strat_a', 'strat_b')
    .replace('value: 100', 'value: 200');
  const stratARestored = stratA.replace('percent: 5', 'percent: 8').replace('value: 100', 'value: 777');
  const stratBullActive = `version: "1.2"
metadata:
  name: 강세장 잔여값 전략
  description: R9 bullPercent check
  tags: []
strategy:
  id: strat_bull
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
risk:
  trailing_stop:
    enabled: true
    percent: 5
    bull_percent: 8
  regime_guard:
    enabled: true
    bull_floor: 42
    regime_lookback: 10
    rsi_period: 14
    trend_period: 20
watch_bot:
  signal_timeframe: 1d
`;

  const docs = new Map<string, string>([
    ['strat_a', stratA],
    ['strat_b', stratB],
    ['strat_bull', stratBullActive],
  ]);
  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  const deleteLog: string[] = [];
  const putDelayById = new Map<string, number>();
  let duplicateDelayMs = 0;
  let duplicateFail = false;
  let deleteDelayMs = 0;
  let restoreDelayMs = 0;
  let failPutId: string | null = null;
  let restoreCount = 0;

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/versions\/[^/]+\/restore$/.test(api)) {
      const id = api.split('/')[3];
      if (restoreDelayMs > 0) await new Promise((r) => setTimeout(r, restoreDelayMs));
      restoreCount += 1;
      docs.set(id, stratARestored);
      return reply({
        success: true,
        data: {
          id,
          storage_id: id,
          name: '전략 A',
          yaml: stratARestored,
          source_sha256: sha(stratARestored),
          readonly: false,
          template: false,
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      return reply({
        success: true,
        data: { versions: [{ version_id: 'v_r9_1', saved_at: '2026-12-29 12:00 (R9버전)', sha256: 'a'.repeat(64) }] },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        const y = docs.get(id) ?? '';
        const name = y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: y, source_sha256: sha(y), readonly: false, template: false } });
      }
      if (req.method() === 'DELETE') {
        if (deleteDelayMs > 0) await new Promise((r) => setTimeout(r, deleteDelayMs));
        deleteLog.push(id);
        docs.delete(id);
        return reply({ success: true, data: { id, deleted: true } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string };
        const isDup = id.includes('_copy');
        const delayMs = isDup ? duplicateDelayMs : (putDelayById.get(id) ?? 0);
        if (delayMs > 0) await new Promise((r) => setTimeout(r, delayMs));
        if ((isDup && duplicateFail) || (!isDup && failPutId === id)) {
          putLog.push({ id, yaml: body.yaml_content, status: 503 });
          return reply({ success: false, message: '서버 일시 오류 (503)' }, 503);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  const clearAndType = async (locator: import('@playwright/test').Locator, text: string) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
    for (const ch of text) {
      await page.keyboard.type(ch);
    }
  };
  const clearOnly = async (locator: import('@playwright/test').Locator) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
  };

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_a&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const nameInput = page.getByLabel('전략 이름');
  await expect(nameInput).toHaveValue('전략 A');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const protSection = page.locator('section[aria-label="상시 보호 규칙"]');
  const exitSection = page.locator('section[aria-label="보유 중 청산 · 분할매매 판정"]');
  const ingredients = page.locator('section[aria-label="사용 재료"]');
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };

  // --- 1. R8-MINOR-2: clear stop-loss % -> switch to ATR 배수 -> type 2.5 -> saves cleanly with no % error ---
  await protSection.getByRole('button', { name: /^손절/ }).click();
  const slPct = protSection.getByLabel('손절 폭 (%)');
  await clearOnly(slPct);
  await expect(saveBtn).toBeDisabled();
  await protSection.getByLabel('기준').selectOption('atr');
  const slAtrMult = protSection.getByLabel('배수', { exact: true });
  await clearAndType(slAtrMult, '2.5');
  await expect(saveBtn).toBeEnabled();
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(1);
  expect(putLog[0].status).toBe(200);
  expect(putLog[0].yaml).not.toContain('.nan');
  expect(putLog[0].yaml).toMatch(/atr_multiplier:\s*2\.5\b/);
  expect(putLog[0].yaml).not.toMatch(/stop_loss:[\s\S]*?percent:/);

  // --- 2. R8-MINOR-3: trading scale_out -> clear value -> switch to 전략 기본 크기 -> value hidden -> save (0 .nan) -> re-open unlocked in graph mode ---
  await page.getByRole('button', { name: /\+ 아니면 \(ELSE IF\) 분기 추가/ }).first().click();
  await page.getByLabel('보조 조건 (선택)').fill('close > open');
  await page.getByRole('button', { name: '분기 추가', exact: true }).click();
  await exitSection.getByRole('button', { name: /\+ 추가매수 · 분할매도/ }).click();
  await exitSection.getByRole('button', { name: '조건 추가', exact: true }).last().click();
  await exitSection.getByLabel('분할매매 행동').selectOption('scale_out');
  await clearOnly(exitSection.getByLabel('값', { exact: true }));
  await expect(saveBtn).toBeDisabled();
  await exitSection.getByLabel('비중 기준').selectOption('strategy_default');
  await expect(exitSection.getByLabel('값', { exact: true })).toHaveCount(0);
  await expect(exitSection).toContainText('분할매도 (기본 크기)');
  await exitSection.getByRole('button', { name: '완료', exact: true }).click();
  await expect(saveBtn).toBeEnabled();
  const putsBeforeMinor3 = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBeforeMinor3 + 1);
  expect(putLog.at(-1)?.yaml).not.toContain('.nan');
  expect(putLog.at(-1)?.yaml).not.toContain('sizing_value');
  // Re-open A -> must stay unlocked in graph mode (zero foreign-graph-warning)
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  await expect(page.getByTestId('foreign-graph-warning')).toHaveCount(0);

  // --- 3. R8-MINOR-4: enable 시간 청산 -> type 25:99 -> disable 시간 청산 -> saves cleanly without 25:99 ---
  await protSection.getByRole('button', { name: /시간 청산/ }).click();
  await protSection.getByLabel('시간 청산 사용').check();
  const forceExitInput = protSection.getByLabel('강제 청산 시각 (HH:MM)');
  await forceExitInput.fill('25:99');
  await expect(saveBtn).toBeDisabled();
  await protSection.getByLabel('시간 청산 사용').uncheck();
  await expect(saveBtn).toBeEnabled();
  const putsBeforeMinor4 = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBeforeMinor4 + 1);
  expect(putLog.at(-1)?.yaml).not.toContain('25:99');

  // --- 4. 참고: Ultimate Oscillator period1 2.5 blocked; failed save does NOT leak into deleteDialog; disabled 강세장 판정 leftover bullPercent & no raw RISK_FIELD_INVALID ---
  await ingredients.getByRole('button', { name: /지표 추가/ }).click();
  await ingredients.getByLabel('지표 검색').fill('ultosc');
  await ingredients.getByRole('button', { name: '추가', exact: true }).click();
  await ingredients.getByRole('button', { name: /궁극 오실레이터/ }).first().click();
  const p1Input = ingredients.getByLabel('period1', { exact: true });
  await clearAndType(p1Input, '2.5');
  await expect(saveBtn).toBeDisabled();
  await expect(page.getByTestId('strategy-build-error')).toContainText('정수로');
  await clearAndType(p1Input, '7');
  await expect(saveBtn).toBeEnabled();
  await ingredients.getByRole('button', { name: '완료', exact: true }).click();
  // Save A cleanly
  const putsBeforeFailLeak = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBeforeFailLeak + 1);

  // Failed save error must NOT bleed into deleteDialog
  failPutId = 'strat_a';
  await nameInput.fill('전략 A 실패누출검사');
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBeforeFailLeak + 2);
  await expect(page.getByRole('alert').filter({ hasText: '503' })).toBeVisible();
  failPutId = null;
  await page.getByRole('button', { name: '삭제', exact: true }).click();
  const openDelDlg = page.locator('dialog[open]');
  await expect(openDelDlg).toContainText('전략 삭제 확인');
  await expect(openDelDlg.getByTestId('dialog-save-error')).toHaveCount(0);
  await openDelDlg.getByRole('button', { name: '취소', exact: true }).click();

  // Disabling 강세장 판정 clears bullPercent cleanly & UI risk alerts strip raw (RISK_FIELD_INVALID: ...) suffix
  await clickSidebar('강세장 잔여값 전략');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('강세장 잔여값 전략');
  await protSection.getByRole('button', { name: /^고점 추적/ }).click();
  const bullPctInput = protSection.getByLabel(/강세장 추적 폭/);
  await expect(bullPctInput).toHaveValue('8');
  await clearAndType(bullPctInput, '-5');
  await expect(protSection.getByRole('alert')).toBeVisible();
  await expect(protSection.getByRole('alert')).not.toContainText('RISK_FIELD_INVALID');
  await expect(saveBtn).toBeDisabled();
  await protSection.getByRole('button', { name: /^강세장 판정/ }).click();
  await protSection.getByLabel('강세장 판정 사용').uncheck();
  await expect(saveBtn).toBeEnabled();
  await saveBtn.click();
  await expect.poll(() => putLog.at(-1)?.id).toBe('strat_bull');
  expect(putLog.at(-1)?.yaml).not.toContain('bull_percent');

  // --- 5. R8-MINOR-1: All 7 async race & background error notification scenarios ---
  // Reset strat_a to clean % stop-loss version and open it
  docs.set('strat_a', stratA);
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // (5a) Slow duplicate A -> clear ATR multiplier -> duplicate finishes -> type 2.5 -> stays 2.5 (NOT 22.5)
  await protSection.getByRole('button', { name: /^손절/ }).click();
  await protSection.getByLabel('기준').selectOption('atr');
  await saveBtn.click();
  await expect.poll(() => putLog.at(-1)?.id).toBe('strat_a');
  duplicateDelayMs = 800;
  const putsBeforeDupRace = putLog.length;
  await page.getByRole('button', { name: '복제', exact: true }).click();
  const atrMultInput = protSection.getByLabel('배수', { exact: true });
  await clearOnly(atrMultInput);
  await expect(atrMultInput).toHaveValue('');
  await expect.poll(() => putLog.length).toBe(putsBeforeDupRace + 1);
  await page.waitForTimeout(150);
  await expect(atrMultInput).toHaveValue('');
  for (const ch of '2.5') {
    await page.keyboard.type(ch);
  }
  await expect(atrMultInput).toHaveValue('2.5');
  duplicateDelayMs = 0;

  // Discard edits and reset strat_a to % stop-loss
  docs.set('strat_a', stratA);
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // (5b) Slow restoreVersion A -> close dialog -> clear stop-loss % -> restore finishes -> cleared state preserved
  restoreDelayMs = 800;
  const restoresBefore = restoreCount;
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.locator('dialog[open]')).toContainText('R9버전');
  await page.locator('dialog[open]').getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  const slPctRestore = protSection.getByLabel('손절 폭 (%)');
  if ((await slPctRestore.count()) === 0) {
    await protSection.getByRole('button', { name: /^손절/ }).click();
  }
  await clearOnly(slPctRestore);
  await expect(slPctRestore).toHaveValue('');
  await expect.poll(() => restoreCount).toBe(restoresBefore + 1);
  await page.waitForTimeout(150);
  await expect(slPctRestore).toHaveValue('');
  await expect(saveBtn).toBeDisabled();
  restoreDelayMs = 0;

  // Reload clean A
  docs.set('strat_a', stratA);
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // (5c) Slow 「저장 후 이동」 A -> 「계속 편집」 -> edit A more -> no jump to B and A's new edits stay intact
  putDelayById.set('strat_a', 800);
  await nameInput.fill('전략 A 1차수정');
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  const putsBeforeSaveMoveCancel = putLog.length;
  await dirtyDlg.getByRole('button', { name: '저장 후 이동', exact: true }).click();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await nameInput.fill('전략 A 2차추가수정');
  await expect.poll(() => putLog.length).toBe(putsBeforeSaveMoveCancel + 1);
  await page.waitForTimeout(200);
  await expect(nameInput).toHaveValue('전략 A 2차추가수정');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  // (5d) Slow 「저장 후 이동」 A -> 「저장하지 않고 이동」 -> edit B -> no reload of B and B's edits stay intact
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  const putsBeforeSaveMoveDiscard = putLog.length;
  await dirtyDlg.getByRole('button', { name: '저장 후 이동', exact: true }).click();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');
  await nameInput.fill('전략 B 이동후수정');
  await expect.poll(() => putLog.length).toBe(putsBeforeSaveMoveDiscard + 1);
  await page.waitForTimeout(200);
  await expect(nameInput).toHaveValue('전략 B 이동후수정');
  putDelayById.delete('strat_a');

  // Discard B edits and reload clean A
  docs.set('strat_a', stratA);
  await clickSidebar('전략 A');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 A');

  // (5e) Slow duplicate A -> switch to B -> duplicate fails (503) -> error banner naming A is shown
  duplicateDelayMs = 600;
  duplicateFail = true;
  const putsBeforeDupFail = putLog.length;
  await page.getByRole('button', { name: '복제', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await expect.poll(() => putLog.length).toBe(putsBeforeDupFail + 1);
  await expect(page.getByRole('alert').filter({ hasText: /전략 A.*복제에 실패/ })).toBeVisible();
  duplicateDelayMs = 0;
  duplicateFail = false;

  // (5f) Slow save A -> 「저장하지 않고 이동」 to B -> save fails (503) -> error banner naming A is shown
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  putDelayById.set('strat_a', 600);
  failPutId = 'strat_a';
  await nameInput.fill('전략 A 저장실패알림');
  const putsBeforeSaveFail = putLog.length;
  await saveBtn.click();
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 B');
  await expect.poll(() => putLog.length).toBe(putsBeforeSaveFail + 1);
  await expect(page.getByRole('alert').filter({ hasText: /전략 A 저장실패알림.*저장에 실패/ })).toBeVisible();
  putDelayById.delete('strat_a');
  failPutId = null;

  // (5g) Slow delete A -> cancel -> switch to B & edit B -> B's edits stay intact after delete finishes
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  deleteDelayMs = 800;
  await page.getByRole('button', { name: '삭제', exact: true }).click();
  const delDlg = page.locator('dialog[open]');
  await expect(delDlg).toContainText('전략 삭제 확인');
  await delDlg.getByRole('button', { name: '삭제', exact: true }).click();
  await delDlg.getByRole('button', { name: '취소', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await nameInput.fill('전략 B 삭제경합 미저장');
  await expect.poll(() => deleteLog.length).toBe(1);
  await page.waitForTimeout(200);
  await expect(nameInput).toHaveValue('전략 B 삭제경합 미저장');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  deleteDelayMs = 0;
});

test('R10 (BT): R9-MINOR-1 사이드바 삭제 초안 보존·R9-MINOR-2 선행 503 4종 bgError 유지·참고 복원 중 수정 즉시 200 저장', async ({ page }) => {
  test.setTimeout(90_000);
  const stratA = `version: "1.2"
metadata:
  name: 전략 A
  description: R10 BT A
  tags: []
strategy:
  id: strat_a
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: true
    percent: 5
watch_bot:
  signal_timeframe: 1d
`;
  const stratB = stratA
    .replace('전략 A', '전략 B')
    .replace('R10 BT A', 'R10 BT B')
    .replace('strat_a', 'strat_b')
    .replace('value: 100', 'value: 200');
  const stratARestored = stratA.replace('percent: 5', 'percent: 8').replace('value: 100', 'value: 777');

  const docs = new Map<string, string>([
    ['strat_a', stratA],
    ['strat_b', stratB],
  ]);
  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  const deleteLog: Array<{ id: string; status: number }> = [];
  const putDelayById = new Map<string, number>();
  const getDelayById = new Map<string, number>();
  let duplicateDelayMs = 0;
  let duplicateFail = false;
  let deleteDelayMs = 0;
  let deleteFail = false;
  let restoreDelayMs = 0;
  let restoreFail = false;
  let failPutId: string | null = null;
  let restoreCount = 0;

  // Deterministic pre-open 503 barrier: ensures mutation fails BEFORE GET B resolves
  let getBStartedResolve: (() => void) | null = null;
  let getBStartedPromise: Promise<void> | null = null;
  let mutationFailedResolve: (() => void) | null = null;
  let mutationFailedPromise: Promise<void> | null = null;
  const armPreOpenRace = () => {
    getBStartedPromise = new Promise<void>((resolve) => {
      getBStartedResolve = resolve;
    });
    mutationFailedPromise = new Promise<void>((resolve) => {
      mutationFailedResolve = resolve;
    });
  };
  const disarmPreOpenRace = () => {
    getBStartedResolve = null;
    getBStartedPromise = null;
    mutationFailedResolve = null;
    mutationFailedPromise = null;
  };
  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/versions\/[^/]+\/restore$/.test(api)) {
      const id = api.split('/')[3];
      if (restoreFail && getBStartedPromise) {
        await waitWithTimeout(getBStartedPromise, 3000);
      }
      if (restoreDelayMs > 0) await new Promise((r) => setTimeout(r, restoreDelayMs));
      if (restoreFail) {
        mutationFailedResolve?.();
        return reply({ success: false, message: '서버 일시 오류 (503)' }, 503);
      }
      restoreCount += 1;
      docs.set(id, stratARestored);
      return reply({
        success: true,
        data: {
          id,
          storage_id: id,
          name: '전략 A',
          yaml: stratARestored,
          source_sha256: sha(stratARestored),
          readonly: false,
          template: false,
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      return reply({
        success: true,
        data: { versions: [{ version_id: 'v_r10_1', saved_at: '2026-12-30 01:00 (R10버전)', sha256: 'a'.repeat(64) }] },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        if (id === 'strat_b' && getBStartedResolve) {
          getBStartedResolve();
        }
        const gDelay = getDelayById.get(id) ?? 0;
        if (id === 'strat_b' && mutationFailedPromise) {
          await waitWithTimeout(mutationFailedPromise, 3000);
          await new Promise((r) => setTimeout(r, Math.max(gDelay, 200)));
        } else if (gDelay > 0) {
          await new Promise((r) => setTimeout(r, gDelay));
        }
        const y = docs.get(id) ?? '';
        const name = y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: y, source_sha256: sha(y), readonly: false, template: false } });
      }
      if (req.method() === 'DELETE') {
        if (deleteFail && getBStartedPromise) {
          await waitWithTimeout(getBStartedPromise, 3000);
        }
        if (deleteDelayMs > 0) await new Promise((r) => setTimeout(r, deleteDelayMs));
        if (deleteFail) {
          deleteLog.push({ id, status: 503 });
          mutationFailedResolve?.();
          return reply({ success: false, message: '서버 일시 오류 (503)' }, 503);
        }
        deleteLog.push({ id, status: 200 });
        docs.delete(id);
        return reply({ success: true, data: { id, deleted: true } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        const isDup = id.includes('_copy');
        const shouldFail = (isDup && duplicateFail) || (!isDup && failPutId === id);
        if (shouldFail && getBStartedPromise) {
          await waitWithTimeout(getBStartedPromise, 3000);
        }
        const delayMs = isDup ? duplicateDelayMs : (putDelayById.get(id) ?? 0);
        if (delayMs > 0) await new Promise((r) => setTimeout(r, delayMs));
        if (shouldFail) {
          putLog.push({ id, yaml: body.yaml_content, status: 503 });
          mutationFailedResolve?.();
          return reply({ success: false, message: '서버 일시 오류 (503)' }, 503);
        }
        const existing = docs.get(id);
        if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
          putLog.push({ id, yaml: body.yaml_content, status: 409 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  const clearAndType = async (locator: import('@playwright/test').Locator, text: string) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
    for (const ch of text) {
      await page.keyboard.type(ch);
    }
  };
  const clearOnly = async (locator: import('@playwright/test').Locator) => {
    await locator.click();
    await locator.press('ControlOrMeta+a');
    await locator.press('Backspace');
  };

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_a&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const nameInput = page.getByLabel('전략 이름');
  await expect(nameInput).toHaveValue('전략 A');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const protSection = page.locator('section[aria-label="상시 보호 규칙"]');
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');
  const bgErrBanner = page.getByTestId('strategy-bg-error');
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };

  // --- 1. R9-MINOR-1: Left sidebar [내 전략 트리] delayed delete on A -> cancel -> edit A name & clear stop-loss % -> delete finishes -> unsaved draft kept -> fix % -> save 200 OK ---
  await protSection.getByRole('button', { name: /^손절/ }).click();
  const slPct = protSection.getByLabel('손절 폭 (%)');
  await expect(slPct).toHaveValue('5');

  deleteDelayMs = 600;
  await tree.getByRole('button', { name: '전략 A 삭제', exact: true }).click();
  const sidebarDelDlg = page.locator('dialog[open]');
  await expect(sidebarDelDlg).toContainText('전략 삭제 확인');
  await expect(sidebarDelDlg).toContainText('전략 A');
  await sidebarDelDlg.getByRole('button', { name: '삭제', exact: true }).click();
  await sidebarDelDlg.getByRole('button', { name: '취소', exact: true }).click();
  await expect(sidebarDelDlg).toHaveCount(0);

  await nameInput.fill('전략 A 사이드바삭제 초안유지');
  await clearOnly(slPct);
  await expect(slPct).toHaveValue('');
  await expect(saveBtn).toBeDisabled();

  await expect.poll(() => deleteLog.length).toBe(1);
  expect(deleteLog[0]).toEqual({ id: 'strat_a', status: 200 });
  await page.waitForTimeout(150);
  await expect(nameInput).toHaveValue('전략 A 사이드바삭제 초안유지');
  await expect(slPct).toHaveValue('');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  await expect(saveBtn).toBeDisabled();
  deleteDelayMs = 0;

  // Fix % and click [저장] -> 200 OK
  await clearAndType(slPct, '4.5');
  await expect(saveBtn).toBeEnabled();
  const putsBeforeMinor1Save = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBeforeMinor1Save + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 A 사이드바삭제 초안유지');
  expect(putLog.at(-1)?.yaml).toMatch(/percent:\s*4\.5\b/);

  // Restore clean strat_a for R9-MINOR-2 tests
  docs.set('strat_a', stratA);
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');

  // --- 2. R9-MINOR-2: Pre-open 503 race for all 4 mutations (save, duplicate, restoreVersion, delete) ---
  getDelayById.set('strat_b', 500);

  // (2a) save pre-open 503
  armPreOpenRace();
  putDelayById.set('strat_a', 150);
  failPutId = 'strat_a';
  await nameInput.fill('전략 A 선행저장실패');
  const putsBefore2a = putLog.length;
  await saveBtn.click();
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');
  await expect.poll(() => putLog.length).toBe(putsBefore2a + 1);
  expect(putLog.at(-1)?.status).toBe(503);
  await expect(bgErrBanner).toBeVisible();
  await expect(bgErrBanner).toHaveAttribute('role', 'alert');
  await expect(bgErrBanner).toContainText('전략 A 선행저장실패');
  await expect(bgErrBanner).toContainText('저장에 실패');
  await bgErrBanner.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(bgErrBanner).toHaveCount(0);
  putDelayById.delete('strat_a');
  failPutId = null;
  disarmPreOpenRace();

  // (2b) duplicate pre-open 503
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  armPreOpenRace();
  duplicateDelayMs = 150;
  duplicateFail = true;
  const putsBefore2b = putLog.length;
  await page.getByRole('button', { name: '복제', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await expect.poll(() => putLog.length).toBe(putsBefore2b + 1);
  expect(putLog.at(-1)?.status).toBe(503);
  await expect(bgErrBanner).toBeVisible();
  await expect(bgErrBanner).toHaveAttribute('role', 'alert');
  await expect(bgErrBanner).toContainText('전략 A');
  await expect(bgErrBanner).toContainText('복제에 실패');
  await bgErrBanner.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(bgErrBanner).toHaveCount(0);
  duplicateDelayMs = 0;
  duplicateFail = false;
  disarmPreOpenRace();

  // (2c) restoreVersion pre-open 503
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  armPreOpenRace();
  restoreDelayMs = 150;
  restoreFail = true;
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.locator('dialog[open]')).toContainText('R10버전');
  await page.locator('dialog[open]').getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await expect(bgErrBanner).toBeVisible();
  await expect(bgErrBanner).toHaveAttribute('role', 'alert');
  await expect(bgErrBanner).toContainText('전략 A');
  await expect(bgErrBanner).toContainText('버전 복원에 실패');
  await bgErrBanner.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(bgErrBanner).toHaveCount(0);
  restoreDelayMs = 0;
  restoreFail = false;
  disarmPreOpenRace();

  // (2d) delete pre-open 503
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  armPreOpenRace();
  deleteDelayMs = 150;
  deleteFail = true;
  const delsBefore2d = deleteLog.length;
  await page.getByRole('button', { name: '삭제', exact: true }).click();
  const toolbarDelDlg = page.locator('dialog[open]');
  await expect(toolbarDelDlg).toContainText('전략 삭제 확인');
  await toolbarDelDlg.getByRole('button', { name: '삭제', exact: true }).click();
  await toolbarDelDlg.getByRole('button', { name: '취소', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await expect.poll(() => deleteLog.length).toBe(delsBefore2d + 1);
  expect(deleteLog.at(-1)?.status).toBe(503);
  await expect(bgErrBanner).toBeVisible();
  await expect(bgErrBanner).toHaveAttribute('role', 'alert');
  await expect(bgErrBanner).toContainText('전략 A');
  await expect(bgErrBanner).toContainText('삭제에 실패');
  await bgErrBanner.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(bgErrBanner).toHaveCount(0);
  deleteDelayMs = 0;
  deleteFail = false;
  disarmPreOpenRace();
  getDelayById.delete('strat_b');

  // --- 3. R9 참고: Slow restoreVersion on A -> close YAML dialog & edit A -> restore finishes -> edit kept & [저장] returns 200 OK (zero 409!) ---
  await clickSidebar('전략 A');
  await expect(nameInput).toHaveValue('전략 A');
  restoreDelayMs = 700;
  const restoresBefore3 = restoreCount;
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.locator('dialog[open]')).toContainText('R10버전');
  await page.locator('dialog[open]').getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  await nameInput.fill('전략 A 복원중수정 즉시저장');
  await expect.poll(() => restoreCount).toBe(restoresBefore3 + 1);
  await page.waitForTimeout(150);
  await expect(nameInput).toHaveValue('전략 A 복원중수정 즉시저장');
  await expect(saveBtn).toBeEnabled();
  restoreDelayMs = 0;

  const putsBefore3 = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore3 + 1);
  expect(putLog.at(-1)?.id).toBe('strat_a');
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 A 복원중수정 즉시저장');
});

test('R11 (BT): R10-MINOR-1 삭제 중 B 열기 보존·R10-MINOR-2 A→B→A 삭제 처리·참고 1 이동 재재생 차단·참고 2 무수정 복원 200 저장', async ({ page }) => {
  test.setTimeout(90_000);
  const makeYaml = (id: string, name: string, value: number, stopPct = 5) => `version: "1.2"
metadata:
  name: ${name}
  description: R11 BT ${id}
  tags: []
strategy:
  id: ${id}
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: ${value}
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: true
    percent: ${stopPct}
watch_bot:
  signal_timeframe: 1d
`;

  const docs = new Map<string, string>([
    ['strat_tb_m1', makeYaml('strat_tb_m1', '전략 툴바M1', 101)],
    ['strat_sb_m1', makeYaml('strat_sb_m1', '전략 사이드M1', 102)],
    ['strat_tb_m2a', makeYaml('strat_tb_m2a', '전략 툴바M2A', 103)],
    ['strat_tb_m2b', makeYaml('strat_tb_m2b', '전략 툴바M2B', 104)],
    ['strat_sb_m2a', makeYaml('strat_sb_m2a', '전략 사이드M2A', 105)],
    ['strat_sb_m2b', makeYaml('strat_sb_m2b', '전략 사이드M2B', 106)],
    ['strat_ref1_del', makeYaml('strat_ref1_del', '전략 재재생차단', 107)],
    ['strat_ref2', makeYaml('strat_ref2', '전략 복원무수정', 108, 5)],
    ['strat_b', makeYaml('strat_b', '전략 B', 200)],
  ]);
  const stratRef2Restored = makeYaml('strat_ref2', '전략 복원무수정 복원본', 777, 8);

  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  const deleteLog: Array<{ id: string; status: number }> = [];
  const eventOrder: string[] = [];

  // Barrier 1: DELETE A completes BEFORE GET B resolves (R10-MINOR-1)
  let m1TargetDeleteId: string | null = null;
  let m1GetBStartedResolve: (() => void) | null = null;
  let m1GetBStartedPromise: Promise<void> | null = null;
  let m1DeleteCompletedResolve: (() => void) | null = null;
  let m1DeleteCompletedPromise: Promise<void> | null = null;
  const armM1Barrier = (deleteId: string) => {
    eventOrder.length = 0;
    m1TargetDeleteId = deleteId;
    m1GetBStartedPromise = new Promise<void>((r) => { m1GetBStartedResolve = r; });
    m1DeleteCompletedPromise = new Promise<void>((r) => { m1DeleteCompletedResolve = r; });
  };
  const disarmM1Barrier = () => {
    m1TargetDeleteId = null;
    m1GetBStartedResolve = null;
    m1GetBStartedPromise = null;
    m1DeleteCompletedResolve = null;
    m1DeleteCompletedPromise = null;
  };

  // Barrier 2: Manual hold gate for DELETE A (R10-MINOR-2)
  let holdDeleteId: string | null = null;
  let deleteArrivedId: string | null = null;
  let releaseDeleteResolve: (() => void) | null = null;
  let holdDeletePromise: Promise<void> | null = null;
  const armHoldDelete = (id: string) => {
    holdDeleteId = id;
    deleteArrivedId = null;
    holdDeletePromise = new Promise<void>((r) => { releaseDeleteResolve = r; });
  };
  const releaseHoldDelete = () => {
    releaseDeleteResolve?.();
    holdDeleteId = null;
    releaseDeleteResolve = null;
    holdDeletePromise = null;
  };

  // Barrier 3: Manual hold gate for restoreVersion (R10 참고 2)
  let holdRestore = false;
  let restoreArrived = false;
  let releaseRestoreResolve: (() => void) | null = null;
  let holdRestorePromise: Promise<void> | null = null;
  let restoreCount = 0;
  const armHoldRestore = () => {
    holdRestore = true;
    restoreArrived = false;
    holdRestorePromise = new Promise<void>((r) => { releaseRestoreResolve = r; });
  };
  const releaseHoldRestore = () => {
    releaseRestoreResolve?.();
    holdRestore = false;
    releaseRestoreResolve = null;
    holdRestorePromise = null;
  };

  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0, unhandled_count: 0, approved_count: 0, resolved_count: 0 });
    }
    if (api.startsWith('/api/candles/') || api.startsWith('/api/system/ops/')) {
      return reply({ status: 'unavailable', message: 'offline mock' }, 503);
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/versions\/[^/]+\/restore$/.test(api)) {
      const id = api.split('/')[3];
      if (holdRestore) {
        restoreArrived = true;
        await waitWithTimeout(holdRestorePromise, 5000);
      }
      restoreCount += 1;
      docs.set(id, stratRef2Restored);
      return reply({
        success: true,
        data: {
          id,
          storage_id: id,
          name: '전략 복원무수정 복원본',
          yaml: stratRef2Restored,
          source_sha256: sha(stratRef2Restored),
          readonly: false,
          template: false,
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      return reply({
        success: true,
        data: { versions: [{ version_id: 'v_r11_1', saved_at: '2026-12-30 02:00 (R11버전)', sha256: 'b'.repeat(64) }] },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        if (id === 'strat_b' && m1GetBStartedResolve) {
          m1GetBStartedResolve();
          await waitWithTimeout(m1DeleteCompletedPromise, 5000);
          await new Promise((r) => setTimeout(r, 350));
          eventOrder.push('GET_B_SENT');
        }
        const y = docs.get(id) ?? '';
        const name = y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: y, source_sha256: sha(y), readonly: false, template: false } });
      }
      if (req.method() === 'DELETE') {
        if (m1TargetDeleteId === id && m1GetBStartedPromise) {
          await waitWithTimeout(m1GetBStartedPromise, 5000);
        }
        if (holdDeleteId === id && holdDeletePromise) {
          deleteArrivedId = id;
          await waitWithTimeout(holdDeletePromise, 8000);
        }
        deleteLog.push({ id, status: 200 });
        docs.delete(id);
        eventOrder.push(`DELETE_${id}_SENT`);
        if (m1TargetDeleteId === id) {
          m1DeleteCompletedResolve?.();
        }
        return reply({ success: true, data: { id, deleted: true } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        const existing = docs.get(id);
        if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
          putLog.push({ id, yaml: body.yaml_content, status: 409 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_tb_m1&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const nameInput = page.getByLabel('전략 이름');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const switcher = page.getByTestId('strategy-quick-switcher');
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };
  const currentOptionText = () => switcher.locator('option[value=""]').textContent();

  // --- 1a. R10-MINOR-1 (Toolbar): DELETE A completes BEFORE GET B resolves -> B opens cleanly (NOT blank "새 전략") ---
  await expect(nameInput).toHaveValue('전략 툴바M1');
  armM1Barrier('strat_tb_m1');
  await page.getByRole('button', { name: '삭제', exact: true }).click();
  const tbDelDlg1 = page.locator('dialog[open]');
  await expect(tbDelDlg1).toContainText('전략 삭제 확인');
  await tbDelDlg1.getByRole('button', { name: '삭제', exact: true }).click();
  await tbDelDlg1.getByRole('button', { name: '취소', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await expect.poll(currentOptionText).toBe('현재: 전략 B');
  expect(eventOrder).toEqual(['DELETE_strat_tb_m1_SENT', 'GET_B_SENT']);
  disarmM1Barrier();

  // --- 1b. R10-MINOR-1 (Sidebar): Left sidebar DELETE A completes BEFORE GET B resolves -> B opens cleanly ---
  await clickSidebar('전략 사이드M1');
  await expect(nameInput).toHaveValue('전략 사이드M1');
  armM1Barrier('strat_sb_m1');
  await tree.getByRole('button', { name: '전략 사이드M1 삭제', exact: true }).click();
  const sbDelDlg1 = page.locator('dialog[open]');
  await expect(sbDelDlg1).toContainText('전략 삭제 확인');
  await sbDelDlg1.getByRole('button', { name: '삭제', exact: true }).click();
  await sbDelDlg1.getByRole('button', { name: '취소', exact: true }).click();
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await expect.poll(currentOptionText).toBe('현재: 전략 B');
  expect(eventOrder).toEqual(['DELETE_strat_sb_m1_SENT', 'GET_B_SENT']);
  disarmM1Barrier();

  // --- 2a. R10-MINOR-2 (Toolbar, no edits after A->B->A): resets to blank starter ---
  await clickSidebar('전략 툴바M2A');
  await expect(nameInput).toHaveValue('전략 툴바M2A');
  armHoldDelete('strat_tb_m2a');
  await page.getByRole('button', { name: '삭제', exact: true }).click();
  const tbDelDlg2a = page.locator('dialog[open]');
  await tbDelDlg2a.getByRole('button', { name: '삭제', exact: true }).click();
  await tbDelDlg2a.getByRole('button', { name: '취소', exact: true }).click();
  await expect.poll(() => deleteArrivedId).toBe('strat_tb_m2a');
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await clickSidebar('전략 툴바M2A');
  await expect(nameInput).toHaveValue('전략 툴바M2A');
  await expect.poll(currentOptionText).toBe('현재: 전략 툴바M2A');
  releaseHoldDelete();
  await expect.poll(currentOptionText).toBe('새 전략 (미저장)');
  await expect(nameInput).toHaveValue('새 전략');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // --- 2b. R10-MINOR-2 (Toolbar, edited after A->B->A): detaches as unsaved draft -> [저장] 200 OK (zero 409) ---
  await clickSidebar('전략 툴바M2B');
  await expect(nameInput).toHaveValue('전략 툴바M2B');
  armHoldDelete('strat_tb_m2b');
  await page.getByRole('button', { name: '삭제', exact: true }).click();
  const tbDelDlg2b = page.locator('dialog[open]');
  await tbDelDlg2b.getByRole('button', { name: '삭제', exact: true }).click();
  await tbDelDlg2b.getByRole('button', { name: '취소', exact: true }).click();
  await expect.poll(() => deleteArrivedId).toBe('strat_tb_m2b');
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await clickSidebar('전략 툴바M2B');
  await expect(nameInput).toHaveValue('전략 툴바M2B');
  await nameInput.fill('전략 툴바M2B 재열기수정');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  releaseHoldDelete();
  await expect.poll(currentOptionText).toBe('새 전략 (미저장)');
  await expect(nameInput).toHaveValue('전략 툴바M2B 재열기수정');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  const putsBefore2b = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore2b + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 툴바M2B 재열기수정');

  // --- 2c. R10-MINOR-2 (Sidebar, no edits after A->B->A): resets to blank starter ---
  await clickSidebar('전략 사이드M2A');
  await expect(nameInput).toHaveValue('전략 사이드M2A');
  armHoldDelete('strat_sb_m2a');
  await tree.getByRole('button', { name: '전략 사이드M2A 삭제', exact: true }).click();
  const sbDelDlg2a = page.locator('dialog[open]');
  await sbDelDlg2a.getByRole('button', { name: '삭제', exact: true }).click();
  await sbDelDlg2a.getByRole('button', { name: '취소', exact: true }).click();
  await expect.poll(() => deleteArrivedId).toBe('strat_sb_m2a');
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await clickSidebar('전략 사이드M2A');
  await expect(nameInput).toHaveValue('전략 사이드M2A');
  await expect.poll(currentOptionText).toBe('현재: 전략 사이드M2A');
  releaseHoldDelete();
  await expect.poll(currentOptionText).toBe('새 전략 (미저장)');
  await expect(nameInput).toHaveValue('새 전략');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // --- 2d. R10-MINOR-2 (Sidebar, edited after A->B->A): detaches as unsaved draft -> [저장] 200 OK (zero 409) ---
  await clickSidebar('전략 사이드M2B');
  await expect(nameInput).toHaveValue('전략 사이드M2B');
  armHoldDelete('strat_sb_m2b');
  await tree.getByRole('button', { name: '전략 사이드M2B 삭제', exact: true }).click();
  const sbDelDlg2b = page.locator('dialog[open]');
  await sbDelDlg2b.getByRole('button', { name: '삭제', exact: true }).click();
  await sbDelDlg2b.getByRole('button', { name: '취소', exact: true }).click();
  await expect.poll(() => deleteArrivedId).toBe('strat_sb_m2b');
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await clickSidebar('전략 사이드M2B');
  await expect(nameInput).toHaveValue('전략 사이드M2B');
  await nameInput.fill('전략 사이드M2B 재열기수정');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  releaseHoldDelete();
  await expect.poll(currentOptionText).toBe('새 전략 (미저장)');
  await expect(nameInput).toHaveValue('전략 사이드M2B 재열기수정');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();
  const putsBefore2d = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore2d + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 사이드M2B 재열기수정');

  // --- 3. R10 참고 1: Sidebar delete -> navigate to /backtest/markets/candle-store and return -> past deletion notice NOT replayed ---
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await tree.getByRole('button', { name: '전략 재재생차단 삭제', exact: true }).click();
  const ref1DelDlg = page.locator('dialog[open]');
  await ref1DelDlg.getByRole('button', { name: '삭제', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: '전략 재재생차단' })).toBeVisible();

  await page.locator('aside[aria-label="백테스터 탐색"]').getByRole('link', { name: '데이터 상태', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/markets\/candle-store/);
  await page.locator('aside[aria-label="백테스터 탐색"]').getByRole('link', { name: '백테스트 · 전략', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/backtest/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await page.waitForTimeout(200);
  await expect(page.getByRole('status').filter({ hasText: '전략 재재생차단' })).toHaveCount(0);

  // --- 4. R10 참고 2: Slow restoreVersion on A -> close YAML dialog, open & close "+ 새 전략 / 템플릿" without editing A -> restore finishes -> restored applied & edit + [저장] 200 OK (zero 409) ---
  await clickSidebar('전략 복원무수정');
  await expect(nameInput).toHaveValue('전략 복원무수정');
  armHoldRestore();
  const restoresBefore4 = restoreCount;
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.locator('dialog[open]')).toContainText('R11버전');
  await page.locator('dialog[open]').getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await expect.poll(() => restoreArrived).toBe(true);
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  // Open & close "+ 새 전략 / 템플릿" without editing A
  await page.getByTestId('strategy-flow-editor').getByRole('button', { name: /새 전략 \/ 템플릿/ }).click();
  const tplDlg = page.locator('dialog[open]');
  await expect(tplDlg).toContainText('새 전략 / 템플릿 선택');
  await tplDlg.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  releaseHoldRestore();
  await expect.poll(() => restoreCount).toBe(restoresBefore4 + 1);
  await expect(nameInput).toHaveValue('전략 복원무수정 복원본');
  await expect(page.getByRole('status').filter({ hasText: '선택한 버전으로 복원했습니다' })).toBeVisible();

  await nameInput.fill('전략 복원무수정 복원후저장');
  const putsBefore4 = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore4 + 1);
  expect(putLog.at(-1)?.id).toBe('strat_ref2');
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 복원무수정 복원후저장');
  expect(putLog.at(-1)?.yaml).toMatch(/percent:\s*8\b/);
});

test('R12 (BT): R11-MINOR-1 다른 화면 새 전략 진입·참고 1 지연 저장 덮어쓰기 경고·참고 2 복원 후 B 503 clean 유지·R10 참고 1 삭제 미재재생', async ({ page }) => {
  test.setTimeout(90_000);
  const makeYaml = (id: string, name: string, value: number, stopPct = 5) => `version: "1.2"
metadata:
  name: ${name}
  description: R12 BT ${id}
  tags: []
strategy:
  id: ${id}
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: ${value}
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: true
    percent: ${stopPct}
watch_bot:
  signal_timeframe: 1d
`;

  const docs = new Map<string, string>([
    ['strat_ref1', makeYaml('strat_ref1', '전략 저장참고1', 101, 5)],
    ['strat_ref2', makeYaml('strat_ref2', '전략 복원참고2', 102, 5)],
    ['strat_ref1_del', makeYaml('strat_ref1_del', '전략 재재생차단R12', 103, 5)],
    ['strat_b', makeYaml('strat_b', '전략 B', 200, 5)],
  ]);
  const stratRef2Restored = makeYaml('strat_ref2', '전략 복원참고2 복원본', 777, 8);

  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  const eventOrder: string[] = [];

  // Barrier 1: Manual hold gate for PUT (R11 참고 1)
  let holdPutId: string | null = null;
  let putArrivedId: string | null = null;
  let releasePutResolve: (() => void) | null = null;
  let holdPutPromise: Promise<void> | null = null;
  const armHoldPut = (id: string) => {
    holdPutId = id;
    putArrivedId = null;
    holdPutPromise = new Promise<void>((r) => { releasePutResolve = r; });
  };
  const releaseHoldPut = () => {
    releasePutResolve?.();
    holdPutId = null;
    releasePutResolve = null;
    holdPutPromise = null;
  };

  // Barrier 2: Manual hold gate for restoreVersion (R11 참고 2)
  let holdRestore = false;
  let restoreArrived = false;
  let releaseRestoreResolve: (() => void) | null = null;
  let holdRestorePromise: Promise<void> | null = null;
  let restoreCount = 0;
  const armHoldRestore = () => {
    holdRestore = true;
    restoreArrived = false;
    holdRestorePromise = new Promise<void>((r) => { releaseRestoreResolve = r; });
  };
  const releaseHoldRestore = () => {
    releaseRestoreResolve?.();
    holdRestore = false;
    releaseRestoreResolve = null;
    holdRestorePromise = null;
  };

  // Barrier 3: Manual hold gate for GET B failing with 503 AFTER restore completes (R11 참고 2)
  let holdGetBFailId: string | null = null;
  let getBFailArrived = false;
  let getBFailDone = false;
  let releaseGetBFailResolve: (() => void) | null = null;
  let holdGetBFailPromise: Promise<void> | null = null;
  const armHoldGetBFail = (id: string) => {
    holdGetBFailId = id;
    getBFailArrived = false;
    getBFailDone = false;
    holdGetBFailPromise = new Promise<void>((r) => { releaseGetBFailResolve = r; });
  };
  const releaseHoldGetBFail = () => {
    releaseGetBFailResolve?.();
    holdGetBFailId = null;
    releaseGetBFailResolve = null;
    holdGetBFailPromise = null;
  };

  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, old_unhandled_count: 0, unhandled_gap_count: 0, approved_excluded_gap_count: 0, unhandled_count: 0, approved_count: 0, resolved_count: 0 });
    }
    if (api === '/api/collection-targets/kr' || api === '/api/collection-targets/us') {
      return reply({
        targets: {
          version: 1,
          mode: 'list',
          symbols: [],
          excluded_symbols: [],
          updated_at: '2026-12-30T00:00:00Z',
        },
        effective_symbols: [],
        excluded_symbols: [],
        observed_at: '2026-12-30T00:00:00Z',
        minute_collection_default: false,
        minute_periods: ['1m'],
        symbol_minute_overrides: {},
        effective_minute_count: 0,
      });
    }
    if (api === '/api/collection-targets/kr/progress' || api === '/api/collection-targets/us/progress') {
      return reply({ progress: { symbols: [] } });
    }
    if (api === '/api/collection-targets/kr/data' || api === '/api/collection-targets/us/data') {
      return reply({ total: 0, items: [], data_observed_at: '2026-12-30T00:00:00Z' });
    }
    if (api === '/api/collection-targets/kr/trash' || api === '/api/collection-targets/us/trash') {
      return reply({ total: 0, items: [] });
    }
    if (api.startsWith('/api/symbols/')) {
      return reply({ items: [] });
    }
    if (api.startsWith('/api/workspace/backtester/')) {
      return reply({ stocks: [] });
    }
    if (api.startsWith('/api/candles/') || api.startsWith('/api/system/ops/')) {
      return reply({ status: 'unavailable', message: 'offline mock' }, 503);
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/versions\/[^/]+\/restore$/.test(api)) {
      const id = api.split('/')[3];
      if (holdRestore) {
        restoreArrived = true;
        await waitWithTimeout(holdRestorePromise, 8000);
      }
      restoreCount += 1;
      docs.set(id, stratRef2Restored);
      eventOrder.push('RESTORE_SENT');
      return reply({
        success: true,
        data: {
          id,
          storage_id: id,
          name: '전략 복원참고2 복원본',
          yaml: stratRef2Restored,
          source_sha256: sha(stratRef2Restored),
          readonly: false,
          template: false,
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      return reply({
        success: true,
        data: { versions: [{ version_id: 'v_r12_1', saved_at: '2026-12-30 03:00 (R12버전)', sha256: 'c'.repeat(64) }] },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        if (holdGetBFailId === id && holdGetBFailPromise) {
          getBFailArrived = true;
          await waitWithTimeout(holdGetBFailPromise, 8000);
          getBFailDone = true;
          eventOrder.push('GET_B_503_SENT');
          return reply({ success: false, message: 'B 조회 일시 오류 (503)' }, 503);
        }
        const y = docs.get(id) ?? '';
        const name = y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: y, source_sha256: sha(y), readonly: false, template: false } });
      }
      if (req.method() === 'DELETE') {
        docs.delete(id);
        return reply({ success: true, data: { id, deleted: true } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        if (holdPutId === id && holdPutPromise) {
          putArrivedId = id;
          await waitWithTimeout(holdPutPromise, 8000);
        }
        const existing = docs.get(id);
        if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
          putLog.push({ id, yaml: body.yaml_content, status: 409 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  const aside = page.locator('aside[aria-label="백테스터 탐색"]');
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const sidebarNewBtn = tree.locator('button.mr-tree-new-btn');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };

  // --- ① R11-MINOR-1: /backtest/markets/candle-store -> click sidebar "+ 새 전략 / 템플릿" -> navigates to /backtest?tab=design & opens template dialog ---
  await page.goto(`${base}/backtest/markets/candle-store`);
  await expect(sidebarNewBtn).toBeVisible();
  await sidebarNewBtn.click();
  await expect(page).toHaveURL(/\/backtest\/backtest\?tab=design/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const tplDlg1 = page.locator('dialog[open]');
  await expect(tplDlg1).toContainText('새 전략 / 템플릿 선택');

  // --- ② Close dialog -> visit /backtest/markets/candle-store -> return to /backtest -> dialog does NOT reopen ---
  await tplDlg1.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await aside.getByRole('link', { name: '데이터 상태', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/markets\/candle-store/);
  await aside.getByRole('link', { name: '백테스트 · 전략', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/backtest/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await page.waitForTimeout(250);
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  // --- ③ /backtest/collection-targets -> click sidebar "+ 새 전략 / 템플릿" -> navigates to /backtest?tab=design & opens template dialog (0 external requests) ---
  await aside.getByRole('link', { name: '내 수집 종목', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/collection-targets/);
  await expect(sidebarNewBtn).toBeVisible();
  await sidebarNewBtn.click();
  await expect(page).toHaveURL(/\/backtest\/backtest\?tab=design/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const tplDlg3 = page.locator('dialog[open]');
  await expect(tplDlg3).toContainText('새 전략 / 템플릿 선택');
  await tplDlg3.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  const nameInput = page.getByLabel('전략 이름');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');

  // --- ④ R11 참고 1: Delayed save(A) -> move to B -> reopen A (pre-save) & edit stop-loss % -> first save completes -> overwrite warning notice shown ---
  await clickSidebar('전략 저장참고1');
  await expect(nameInput).toHaveValue('전략 저장참고1');
  armHoldPut('strat_ref1');
  const putsBefore4 = putLog.length;
  await nameInput.fill('전략 저장참고1 이름변경');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_ref1');

  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');

  await clickSidebar('전략 저장참고1');
  await expect(nameInput).toHaveValue('전략 저장참고1');
  await page.getByRole('button', { name: '손절 5%', exact: true }).click();
  await page.getByLabel('손절 폭 (%)').fill('7');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore4 + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  const overwriteNotice = page.getByRole('status').filter({ hasText: '앞서 요청한 저장이 서버에 반영' });
  await expect(overwriteNotice).toBeVisible();
  await expect(overwriteNotice).toContainText('덮어쓰며');
  await expect(overwriteNotice).toContainText('복제');

  // Subsequent save still succeeds with 200 OK (zero 409)
  const putsBefore4b = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore4b + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toMatch(/percent:\s*7\b/);

  // --- ⑤ R11 참고 2: Delayed unedited restoreVersion(A) -> click B (delayed GET B 503) -> restore completes FIRST -> GET B 503 -> A stays restored & clean ---
  await clickSidebar('전략 복원참고2');
  await expect(nameInput).toHaveValue('전략 복원참고2');
  eventOrder.length = 0;
  armHoldRestore();
  armHoldGetBFail('strat_b');
  const restoresBefore5 = restoreCount;
  await page.getByRole('button', { name: /YAML · 이력/ }).click();
  await expect(page.locator('dialog[open]')).toContainText('R12버전');
  await page.locator('dialog[open]').getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await expect.poll(() => restoreArrived).toBe(true);
  await page.locator('dialog[open]').getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  await clickSidebar('전략 B');
  await expect.poll(() => getBFailArrived).toBe(true);

  releaseHoldRestore();
  await expect.poll(() => restoreCount).toBe(restoresBefore5 + 1);
  await expect(nameInput).toHaveValue('전략 복원참고2 복원본');

  releaseHoldGetBFail();
  await expect.poll(() => getBFailDone).toBe(true);
  await expect(page.getByRole('alert').filter({ hasText: 'B 조회 일시 오류 (503)' })).toBeVisible();
  expect(eventOrder).toEqual(['RESTORE_SENT', 'GET_B_503_SENT']);
  await expect(nameInput).toHaveValue('전략 복원참고2 복원본');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);
  await expect(page.getByRole('status').filter({ hasText: '수정 내용은 유지되며' })).toHaveCount(0);

  // --- ⑥ R10 참고 1 regression guard: Sidebar delete A -> visit candle-store -> return -> deletion notice NOT replayed ---
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  await tree.getByRole('button', { name: '전략 재재생차단R12 삭제', exact: true }).click();
  const delDlg6 = page.locator('dialog[open]');
  await delDlg6.getByRole('button', { name: '삭제', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: '전략 재재생차단R12' })).toBeVisible();

  await aside.getByRole('link', { name: '데이터 상태', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/markets\/candle-store/);
  await aside.getByRole('link', { name: '백테스트 · 전략', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/backtest/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await page.waitForTimeout(250);
  await expect(page.getByRole('status').filter({ hasText: '전략 재재생차단R12' })).toHaveCount(0);
});

test('R13 (BT): 참고 1 동일해시 오경고 제거·참고 2 경고 유지/확인 닫기·참고 4 늦은 GET 승격·참고 3 삭제 후 복귀 404 0건·선제 #1 템플릿 조회중 수정 보호·선제 #2 빈 이름 차단', async ({ page }) => {
  test.setTimeout(90_000);
  const makeYaml = (id: string, name: string, value: number, stopPct = 5) => `version: "1.2"
metadata:
  name: ${name}
  description: R13 BT ${id}
  tags: []
strategy:
  id: ${id}
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: ${value}
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: true
    percent: ${stopPct}
watch_bot:
  signal_timeframe: 1d
`;

  const docs = new Map<string, string>([
    ['strat_ref1', makeYaml('strat_ref1', '전략 R13참고1', 101, 5)],
    ['strat_ref2', makeYaml('strat_ref2', '전략 R13참고2', 102, 5)],
    ['strat_ref4', makeYaml('strat_ref4', '전략 R13참고4', 104, 5)],
    ['strat_del_nav', makeYaml('strat_del_nav', '전략 R13삭제이동', 105, 5)],
    ['strat_b', makeYaml('strat_b', '전략 B', 200, 5)],
  ]);
  const tplSlowYaml = makeYaml('tpl_slow', '느린 템플릿', 300, 5);

  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  let delNavGetCount = 0;

  // Barrier 1: Hold PUT response (commitBeforeHold=true simulates server already persisted before slow response)
  let holdPutId: string | null = null;
  let holdPutCommitBefore = false;
  let putArrivedId: string | null = null;
  let releasePutResolve: (() => void) | null = null;
  let holdPutPromise: Promise<void> | null = null;
  const armHoldPut = (id: string, commitBeforeHold: boolean) => {
    holdPutId = id;
    holdPutCommitBefore = commitBeforeHold;
    putArrivedId = null;
    holdPutPromise = new Promise<void>((r) => { releasePutResolve = r; });
  };
  const releaseHoldPut = () => {
    releasePutResolve?.();
    holdPutId = null;
    releasePutResolve = null;
    holdPutPromise = null;
  };

  // Barrier 2: Hold GET (captures pre-save snapshot before waiting)
  let holdGetId: string | null = null;
  let getArrivedId: string | null = null;
  let releaseGetResolve: (() => void) | null = null;
  let holdGetPromise: Promise<void> | null = null;
  const armHoldGet = (id: string) => {
    holdGetId = id;
    getArrivedId = null;
    holdGetPromise = new Promise<void>((r) => { releaseGetResolve = r; });
  };
  const releaseHoldGet = () => {
    releaseGetResolve?.();
    holdGetId = null;
    releaseGetResolve = null;
    holdGetPromise = null;
  };

  // Barrier 3: Hold getTemplateYaml
  let holdTplId: string | null = null;
  let tplArrived = false;
  let releaseTplResolve: (() => void) | null = null;
  let holdTplPromise: Promise<void> | null = null;
  const armHoldTpl = (id: string) => {
    holdTplId = id;
    tplArrived = false;
    holdTplPromise = new Promise<void>((r) => { releaseTplResolve = r; });
  };
  const releaseHoldTpl = () => {
    releaseTplResolve?.();
    holdTplId = null;
    releaseTplResolve = null;
    holdTplPromise = null;
  };

  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, old_unhandled_count: 0, unhandled_gap_count: 0, approved_excluded_gap_count: 0, unhandled_count: 0, approved_count: 0, resolved_count: 0 });
    }
    if (api.startsWith('/api/candles/') || api.startsWith('/api/system/ops/')) {
      return reply({ status: 'unavailable', message: 'offline mock' }, 503);
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') {
      return reply({ success: true, data: [{ id: 'tpl_slow', name: '느린 템플릿', category: 'trend' }] });
    }
    if (/\/api\/files\/templates\/[^/]+$/.test(api)) {
      const id = decodeURIComponent(api.split('/').at(-1)!);
      if (holdTplId === id && holdTplPromise) {
        tplArrived = true;
        await waitWithTimeout(holdTplPromise, 8000);
      }
      return reply({ success: true, data: { id, name: '느린 템플릿', yaml: tplSlowYaml } });
    }
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        if (id === 'strat_del_nav') delNavGetCount += 1;
        if (!docs.has(id)) {
          return reply({ success: false, message: '없는 전략입니다 (404)' }, 404);
        }
        // Snapshot BEFORE any hold so a delayed GET reflects the pre-save version
        const snapYaml = docs.get(id)!;
        const snapName = snapYaml.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        const snapSha = sha(snapYaml);
        if (holdGetId === id && holdGetPromise) {
          getArrivedId = id;
          await waitWithTimeout(holdGetPromise, 8000);
        }
        return reply({ success: true, data: { id, storage_id: id, name: snapName, yaml: snapYaml, source_sha256: snapSha, readonly: false, template: false } });
      }
      if (req.method() === 'DELETE') {
        docs.delete(id);
        return reply({ success: true, data: { id, deleted: true } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        const shouldHold = holdPutId === id && Boolean(holdPutPromise);
        if (shouldHold && holdPutCommitBefore) {
          const existing = docs.get(id);
          if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
            putLog.push({ id, yaml: body.yaml_content, status: 409 });
            return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
          }
          docs.set(id, body.yaml_content);
          putArrivedId = id;
          await waitWithTimeout(holdPutPromise, 8000);
          putLog.push({ id, yaml: body.yaml_content, status: 200 });
          const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
          return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
        }
        if (shouldHold) {
          putArrivedId = id;
          await waitWithTimeout(holdPutPromise, 8000);
        }
        const existing = docs.get(id);
        if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
          putLog.push({ id, yaml: body.yaml_content, status: 409 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  await page.goto(`${base}/backtest/backtest?tab=design&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const aside = page.locator('aside[aria-label="백테스터 탐색"]');
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };
  const nameInput = page.getByLabel('전략 이름');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const switcher = page.getByTestId('strategy-quick-switcher');
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');
  const staleWarning = page.getByTestId('strategy-stale-base-warning');

  // --- ① R12 참고 1: Same-hash late PUT response -> 0 stale-base warning, normal save notice, follow-up save 200 OK ---
  await clickSidebar('전략 R13참고1');
  await expect(nameInput).toHaveValue('전략 R13참고1');
  armHoldPut('strat_ref1', true);
  const putsBefore1 = putLog.length;
  await nameInput.fill('전략 R13참고1 새이름');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_ref1');

  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');

  await clickSidebar('전략 R13참고1');
  await expect(nameInput).toHaveValue('전략 R13참고1 새이름');
  await page.getByRole('button', { name: '손절 5%', exact: true }).click();
  await page.getByLabel('손절 폭 (%)').fill('7');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore1 + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  await expect(page.getByRole('status').filter({ hasText: '전략을 저장했습니다.' })).toBeVisible();
  await expect(staleWarning).toHaveCount(0);

  const putsBefore1b = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore1b + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 R13참고1 새이름');
  expect(putLog.at(-1)?.yaml).toMatch(/percent:\s*7\b/);

  // --- ② R12 참고 2: Pre-save version late PUT response -> stale-base warning stays across further edits and closes on 확인 ---
  await clickSidebar('전략 R13참고2');
  await expect(nameInput).toHaveValue('전략 R13참고2');
  armHoldPut('strat_ref2', false);
  const putsBefore2 = putLog.length;
  await nameInput.fill('전략 R13참고2 이름변경');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_ref2');

  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');

  await clickSidebar('전략 R13참고2');
  await expect(nameInput).toHaveValue('전략 R13참고2');
  if ((await page.getByLabel('손절 폭 (%)').count()) === 0) {
    await page.getByRole('button', { name: '손절 5%', exact: true }).click();
  }
  await page.getByLabel('손절 폭 (%)').fill('7');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore2 + 1);
  await expect(staleWarning).toBeVisible();
  await expect(staleWarning).toContainText('앞서 요청한 저장이 서버에 반영');

  // Additional edit must NOT dismiss stale-base warning
  await page.getByLabel('손절 폭 (%)').fill('8');
  await expect(staleWarning).toBeVisible();
  await staleWarning.getByRole('button', { name: '확인', exact: true }).click();
  await expect(staleWarning).toHaveCount(0);

  // Discard dirty edits cleanly
  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 B');

  // --- ③ R12 참고 4: Delayed GET A (old snapshot) arrives AFTER PUT A finishes -> promoted to saved version & follow-up save 200 OK (0 409) ---
  await clickSidebar('전략 R13참고4');
  await expect(nameInput).toHaveValue('전략 R13참고4');
  armHoldPut('strat_ref4', false);
  const putsBefore3 = putLog.length;
  await nameInput.fill('전략 R13참고4 저장본');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_ref4');

  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 B');

  armHoldGet('strat_ref4');
  await clickSidebar('전략 R13참고4');
  await expect.poll(() => getArrivedId).toBe('strat_ref4');

  // Release PUT A first -> completes with 200 -> then release stale GET A
  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore3 + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  await page.waitForTimeout(150);
  releaseHoldGet();

  await expect(nameInput).toHaveValue('전략 R13참고4 저장본');
  await nameInput.fill('전략 R13참고4 후속저장');
  const putsBefore3b = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore3b + 1);
  expect(putLog.at(-1)?.id).toBe('strat_ref4');
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 R13참고4 후속저장');

  // --- ④ R12 참고 3: Select A -> visit candle-store -> delete A from sidebar -> return to /backtest -> 0 GET strat_del_nav/yaml (0 404) ---
  await clickSidebar('전략 R13삭제이동');
  await expect(nameInput).toHaveValue('전략 R13삭제이동');
  await aside.getByRole('link', { name: '데이터 상태', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/markets\/candle-store/);

  await tree.getByRole('button', { name: '전략 R13삭제이동 삭제', exact: true }).click();
  const delDlg4 = page.locator('dialog[open]');
  await delDlg4.getByRole('button', { name: '삭제', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  delNavGetCount = 0;
  await aside.getByRole('link', { name: '백테스트 · 전략', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/backtest/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await page.waitForTimeout(300);
  expect(delNavGetCount).toBe(0);
  await expect(page.getByRole('alert').filter({ hasText: '404' })).toHaveCount(0);

  // --- ⑤ 선제 #1: In-flight edit during delayed getTemplateYaml prompts unsaved-changes-dialog and preserves edits on 계속 편집 ---
  await clickSidebar('전략 B');
  await expect(nameInput).toHaveValue('전략 B');
  armHoldTpl('tpl_slow');
  await switcher.selectOption('tpl_slow');
  await expect.poll(() => tplArrived).toBe(true);
  await nameInput.fill('템플릿 조회중 수정');
  releaseHoldTpl();
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('템플릿 조회중 수정');

  // --- ⑥ 선제 #2: Empty strategy name blocks save with Korean build error and recovers on re-entry ---
  await nameInput.fill('');
  const buildErr = page.getByTestId('strategy-build-error');
  await expect(buildErr).toBeVisible();
  await expect(buildErr).toContainText('전략 이름을 입력해 주세요.');
  await expect(saveBtn).toBeDisabled();

  await nameInput.fill('복원된 전략 이름');
  await expect(buildErr).toHaveCount(0);
  await expect(saveBtn).toBeEnabled();
});

test('R14 (BT): R13-MINOR-2 다른 탭 H3 재조회·참고 1 확인창 중 저장 재조회·참고 3 503 경고 유지·참고 2 트리 삭제 ?id= 제거·참고 4 트리 복제 원문 보존', async ({ page }) => {
  test.setTimeout(90_000);
  const makeYaml = (id: string, name: string, value: number, stopPct = 5) => `version: "1.2"
metadata:
  name: ${name}
  description: R14 BT ${id}
  tags: []
strategy:
  id: ${id}
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: ${value}
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: true
    percent: ${stopPct}
watch_bot:
  signal_timeframe: 1d
`;

  const docs = new Map<string, string>([
    ['strat_r14_m2', makeYaml('strat_r14_m2', '전략 R14마이너2', 101, 5)],
    ['strat_r14_ref1', makeYaml('strat_r14_ref1', '전략 R14참고1', 102, 5)],
    ['strat_r14_ref3', makeYaml('strat_r14_ref3', '전략 R14참고3', 103, 5)],
    ['strat_del_url', makeYaml('strat_del_url', '전략 R14URL삭제', 104, 5)],
    ['strat_bad_op', makeYaml('strat_bad_op', '전략 R14복제오류', 105, 5)],
    ['strat_b', makeYaml('strat_b', '전략 B', 200, 5)],
  ]);

  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  const getCountById = new Map<string, number>();
  let delUrlGetCount = 0;
  let failPut503Id: string | null = null;

  // Barrier 1: Hold PUT response
  let holdPutId: string | null = null;
  let holdPutCommitBefore = false;
  let putArrivedId: string | null = null;
  let releasePutResolve: (() => void) | null = null;
  let holdPutPromise: Promise<void> | null = null;
  const armHoldPut = (id: string, commitBeforeHold: boolean) => {
    holdPutId = id;
    holdPutCommitBefore = commitBeforeHold;
    putArrivedId = null;
    holdPutPromise = new Promise<void>((r) => { releasePutResolve = r; });
  };
  const releaseHoldPut = () => {
    releasePutResolve?.();
    holdPutId = null;
    releasePutResolve = null;
    holdPutPromise = null;
  };

  // Barrier 2: Hold GET (snapshots current docs BEFORE waiting)
  let holdGetId: string | null = null;
  let getArrivedId: string | null = null;
  let releaseGetResolve: (() => void) | null = null;
  let holdGetPromise: Promise<void> | null = null;
  const armHoldGet = (id: string) => {
    holdGetId = id;
    getArrivedId = null;
    holdGetPromise = new Promise<void>((r) => { releaseGetResolve = r; });
  };
  const releaseHoldGet = () => {
    releaseGetResolve?.();
    holdGetId = null;
    releaseGetResolve = null;
    holdGetPromise = null;
  };

  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, old_unhandled_count: 0, unhandled_gap_count: 0, approved_excluded_gap_count: 0, unhandled_count: 0, approved_count: 0, resolved_count: 0 });
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        if (id === 'strat_del_url') delUrlGetCount += 1;
        if (id === 'strat_bad_op') {
          return reply({ success: false, message: 'OPERATOR_UNSUPPORTED: bad_op' }, 422);
        }
        if (!docs.has(id)) {
          return reply({ success: false, message: '없는 전략입니다 (404)' }, 404);
        }
        getCountById.set(id, (getCountById.get(id) ?? 0) + 1);
        const snapYaml = docs.get(id)!;
        const snapName = snapYaml.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        const snapSha = sha(snapYaml);
        if (holdGetId === id && holdGetPromise) {
          getArrivedId = id;
          await waitWithTimeout(holdGetPromise, 8000);
        }
        return reply({ success: true, data: { id, storage_id: id, name: snapName, yaml: snapYaml, source_sha256: snapSha, readonly: false, template: false } });
      }
      if (req.method() === 'DELETE') {
        docs.delete(id);
        return reply({ success: true, data: { id, deleted: true } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        if (failPut503Id === id) {
          putLog.push({ id, yaml: body.yaml_content, status: 503 });
          return reply({ success: false, message: '저장소 일시 오류 (503)' }, 503);
        }
        const shouldHold = holdPutId === id && Boolean(holdPutPromise);
        if (shouldHold && holdPutCommitBefore) {
          const existing = docs.get(id);
          if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
            putLog.push({ id, yaml: body.yaml_content, status: 409 });
            return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
          }
          docs.set(id, body.yaml_content);
          const committedName = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
          const committedSha = sha(body.yaml_content);
          putArrivedId = id;
          await waitWithTimeout(holdPutPromise, 8000);
          putLog.push({ id, yaml: body.yaml_content, status: 200 });
          return reply({ success: true, data: { id, storage_id: id, name: committedName, yaml: body.yaml_content, source_sha256: committedSha, readonly: false, template: false } });
        }
        if (shouldHold) {
          putArrivedId = id;
          await waitWithTimeout(holdPutPromise, 8000);
        }
        const existing = docs.get(id);
        if (existing && body.expected_sha256 && body.expected_sha256 !== sha(existing)) {
          putLog.push({ id, yaml: body.yaml_content, status: 409 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  await page.goto(`${base}/backtest/backtest?tab=design&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };
  const nameInput = page.getByLabel('전략 이름');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');
  const staleWarning = page.getByTestId('strategy-stale-base-warning');

  // --- ① R13-MINOR-2: Other tab saves H3 while my PUT(H2) & GET(H3) overlap -> re-fetch keeps H3 & follow-up save 200 OK ---
  await clickSidebar('전략 R14마이너2');
  await expect(nameInput).toHaveValue('전략 R14마이너2');
  armHoldPut('strat_r14_m2', true);
  const putsBefore1 = putLog.length;
  await nameInput.fill('전략 R14마이너2 내저장H2');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_r14_m2');

  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 B');

  // Another tab saves H3 on server
  docs.set('strat_r14_m2', makeYaml('strat_r14_m2', '전략 R14마이너2 다른탭H3', 333, 5));

  // Reopen A: GET A reads H3 and is delayed
  const getsBefore1 = getCountById.get('strat_r14_m2') ?? 0;
  armHoldGet('strat_r14_m2');
  await clickSidebar('전략 R14마이너2');
  await expect.poll(() => getArrivedId).toBe('strat_r14_m2');

  // Release PUT A (H2) first -> then release delayed GET A (H3) -> re-fetch returns H3
  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore1 + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  await page.waitForTimeout(150);
  releaseHoldGet();

  await expect(nameInput).toHaveValue('전략 R14마이너2 다른탭H3');
  expect((getCountById.get('strat_r14_m2') ?? 0) - getsBefore1).toBeGreaterThanOrEqual(2);
  await nameInput.fill('전략 R14마이너2 H3후속저장');
  const putsBefore1b = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore1b + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 R14마이너2 H3후속저장');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // --- ② 참고 1: PUT A (H2) completes while unsaved-changes-dialog is open -> 저장하지 않고 이동 re-fetches H2 & follow-up save 200 OK ---
  await clickSidebar('전략 R14참고1');
  await expect(nameInput).toHaveValue('전략 R14참고1');
  armHoldPut('strat_r14_ref1', false);
  const putsBefore2 = putLog.length;
  await nameInput.fill('전략 R14참고1 저장본H2');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_r14_ref1');

  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 B');

  armHoldGet('strat_r14_ref1');
  await clickSidebar('전략 R14참고1');
  await expect.poll(() => getArrivedId).toBe('strat_r14_ref1');
  await nameInput.fill('전략 B 확인창유도수정');
  releaseHoldGet();
  await expect(dirtyDlg).toBeVisible();

  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore2 + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  await page.waitForTimeout(150);

  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 R14참고1 저장본H2');

  await nameInput.fill('전략 R14참고1 H2후속저장');
  const putsBefore2b = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore2b + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  expect(putLog.at(-1)?.yaml).toContain('전략 R14참고1 H2후속저장');
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // --- ③ 참고 3: strategy-stale-base-warning survives 503 save failure and clears on 200 save ---
  await clickSidebar('전략 R14참고3');
  await expect(nameInput).toHaveValue('전략 R14참고3');
  armHoldPut('strat_r14_ref3', false);
  const putsBefore3 = putLog.length;
  await nameInput.fill('전략 R14참고3 선행저장');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_r14_ref3');

  await clickSidebar('전략 B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(nameInput).toHaveValue('전략 B');

  await clickSidebar('전략 R14참고3');
  await expect(nameInput).toHaveValue('전략 R14참고3');
  await page.getByRole('button', { name: '손절 5%', exact: true }).click();
  await page.getByLabel('손절 폭 (%)').fill('7');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore3 + 1);
  await expect(staleWarning).toBeVisible();

  failPut503Id = 'strat_r14_ref3';
  const putsBefore3Fail = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore3Fail + 1);
  expect(putLog.at(-1)?.status).toBe(503);
  await expect(page.getByRole('alert').filter({ hasText: '503' })).toBeVisible();
  await expect(staleWarning).toBeVisible();

  failPut503Id = null;
  const putsBefore3Ok = putLog.length;
  await saveBtn.click();
  await expect.poll(() => putLog.length).toBe(putsBefore3Ok + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  await expect(staleWarning).toHaveCount(0);
  await expect(page.getByText('저장 필요', { exact: true })).toHaveCount(0);

  // --- ④ 참고 2: Navigate with ?id=strat_del_url -> delete from left tree -> ?id= removed -> reload has 0 GET strat_del_url (0 404) ---
  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_del_url&market=kr&symbol=005930`);
  await expect(nameInput).toHaveValue('전략 R14URL삭제');
  expect(page.url()).toContain('id=strat_del_url');

  await tree.getByRole('button', { name: '전략 R14URL삭제 삭제', exact: true }).click();
  const delDlg4 = page.locator('dialog[open]');
  await delDlg4.getByRole('button', { name: '삭제', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await expect.poll(() => page.url().includes('id=strat_del_url')).toBe(false);

  delUrlGetCount = 0;
  await page.reload();
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await page.waitForTimeout(300);
  expect(delUrlGetCount).toBe(0);
  await expect(page.getByRole('alert').filter({ hasText: '404' })).toHaveCount(0);

  // --- ⑤ 참고 4: Left tree duplicate with OPERATOR_UNSUPPORTED: bad_op shows Korean guidance AND raw (OPERATOR_UNSUPPORTED: bad_op) ---
  await tree.getByRole('button', { name: '전략 R14복제오류 복제', exact: true }).click();
  const treeAlert = tree.getByRole('alert');
  await expect(treeAlert).toBeVisible();
  await expect(treeAlert).toContainText('지원하지 않는 비교 연산자입니다.');
  await expect(treeAlert).toContainText('(OPERATOR_UNSUPPORTED: bad_op)');
});

test('R15 (BT): R14-MINOR-1 확인창 뒤 재조회 중 새 입력 보호·R14-MINOR-3 트리 복제 네트워크/502/검증 오류 구분', async ({ page }) => {
  test.setTimeout(90_000);
  const makeYaml = (id: string, name: string, value: number, stopPct = 5) => `version: "1.2"
metadata:
  name: ${name}
  description: R15 BT ${id}
  tags: []
strategy:
  id: ${id}
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: ${value}
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: true
    percent: ${stopPct}
watch_bot:
  signal_timeframe: 1d
`;

  const docs = new Map<string, string>([
    ['strat_r15_a', makeYaml('strat_r15_a', '전략 R15A', 101, 5)],
    ['strat_r15_b', makeYaml('strat_r15_b', '전략 R15B', 202, 5)],
    ['strat_r15_dup', makeYaml('strat_r15_dup', '전략 R15복제대상', 303, 5)],
  ]);

  const putLog: Array<{ id: string; yaml: string; status: number }> = [];
  let dupErrorMode: 'abort' | '502' | 'validation' = 'abort';

  // Barrier 1: Hold PUT A
  let holdPutId: string | null = null;
  let putArrivedId: string | null = null;
  let releasePutResolve: (() => void) | null = null;
  let holdPutPromise: Promise<void> | null = null;
  const armHoldPut = (id: string) => {
    holdPutId = id;
    putArrivedId = null;
    holdPutPromise = new Promise<void>((r) => { releasePutResolve = r; });
  };
  const releaseHoldPut = () => {
    releasePutResolve?.();
    holdPutId = null;
    releasePutResolve = null;
    holdPutPromise = null;
  };

  // Barrier 2: Hold GET A (re-armable for #1 and #2 re-fetch)
  let holdGetId: string | null = null;
  let getArrivedCount = 0;
  let releaseGetResolve: (() => void) | null = null;
  let holdGetPromise: Promise<void> | null = null;
  const armHoldGet = (id: string) => {
    holdGetId = id;
    holdGetPromise = new Promise<void>((r) => { releaseGetResolve = r; });
  };
  const releaseHoldGet = () => {
    releaseGetResolve?.();
    holdGetId = null;
    releaseGetResolve = null;
    holdGetPromise = null;
  };

  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, old_unhandled_count: 0, unhandled_gap_count: 0, approved_excluded_gap_count: 0, unhandled_count: 0, approved_count: 0, resolved_count: 0 });
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'GET') {
        if (id === 'strat_r15_dup') {
          if (dupErrorMode === 'abort') return route.abort('failed');
          if (dupErrorMode === '502') {
            return route.fulfill({
              status: 502,
              contentType: 'text/html',
              body: '<html><body><h1>502 Bad Gateway</h1></body></html>',
            });
          }
          return reply({ success: false, message: 'OPERATOR_UNSUPPORTED: bad_op' }, 422);
        }
        const snapYaml = docs.get(id) ?? '';
        const snapName = snapYaml.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        const snapSha = sha(snapYaml);
        if (holdGetId === id && holdGetPromise) {
          getArrivedCount += 1;
          await waitWithTimeout(holdGetPromise, 8000);
        }
        return reply({ success: true, data: { id, storage_id: id, name: snapName, yaml: snapYaml, source_sha256: snapSha, readonly: false, template: false } });
      }
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        if (holdPutId === id && holdPutPromise) {
          putArrivedId = id;
          await waitWithTimeout(holdPutPromise, 8000);
        }
        docs.set(id, body.yaml_content);
        putLog.push({ id, yaml: body.yaml_content, status: 200 });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({ success: true, data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: sha(body.yaml_content), readonly: false, template: false } });
      }
    }
    return route.fallback();
  });

  await page.goto(`${base}/backtest/backtest?tab=design&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };
  const nameInput = page.getByLabel('전략 이름');
  const saveBtn = page.getByRole('button', { name: '저장', exact: true });
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');

  // --- ① R14-MINOR-1: New edit during re-fetch after unsaved-changes-dialog re-prompts and preserves edit on 계속 편집 ---
  await clickSidebar('전략 R15A');
  await expect(nameInput).toHaveValue('전략 R15A');

  armHoldPut('strat_r15_a');
  const putsBefore1 = putLog.length;
  await nameInput.fill('전략 R15A 저장본H2');
  await saveBtn.click();
  await expect.poll(() => putArrivedId).toBe('strat_r15_a');

  await clickSidebar('전략 R15B');
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 R15B');

  // Reopen A (old GET #1 delayed) -> edit B -> release GET #1 -> unsaved-changes-dialog opens
  getArrivedCount = 0;
  armHoldGet('strat_r15_a');
  await clickSidebar('전략 R15A');
  await expect.poll(() => getArrivedCount).toBe(1);
  await nameInput.fill('전략 R15B 1차수정');
  releaseHoldGet();
  await expect(dirtyDlg).toBeVisible();

  // While dialog is open, PUT A finishes
  releaseHoldPut();
  await expect.poll(() => putLog.length).toBe(putsBefore1 + 1);
  expect(putLog.at(-1)?.status).toBe(200);
  await page.waitForTimeout(150);

  // Arm GET #2 (re-fetch), click 저장하지 않고 이동, type new name in B while GET #2 is in flight
  armHoldGet('strat_r15_a');
  await dirtyDlg.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect.poll(() => getArrivedCount).toBe(2);

  await nameInput.fill('전략 R15B 재조회중 새입력');
  releaseHoldGet();

  // Dialog must re-appear to protect the new edit; choosing 계속 편집 keeps the new input
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '계속 편집', exact: true }).click();
  await expect(dirtyDlg).toBeHidden();
  await expect(nameInput).toHaveValue('전략 R15B 재조회중 새입력');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  // --- ② R14-MINOR-3: Left tree duplicate distinguishes network abort & 502 HTML from strategy validation errors ---
  const dupBtn = tree.getByRole('button', { name: '전략 R15복제대상 복제', exact: true });
  const treeAlert = tree.getByRole('alert');

  dupErrorMode = 'abort';
  await dupBtn.click();
  await expect(treeAlert).toBeVisible();
  await expect(treeAlert).toContainText('복제 실패:');
  await expect(treeAlert).not.toContainText('서버 검증에서 거절되었습니다');

  dupErrorMode = '502';
  await dupBtn.click();
  await expect(treeAlert).toBeVisible();
  await expect(treeAlert).toContainText('복제 실패:');
  await expect(treeAlert).not.toContainText('서버 검증에서 거절되었습니다');

  dupErrorMode = 'validation';
  await dupBtn.click();
  await expect(treeAlert).toBeVisible();
  await expect(treeAlert).toContainText('지원하지 않는 비교 연산자입니다.');
  await expect(treeAlert).toContainText('(OPERATOR_UNSUPPORTED: bad_op)');
});

test('R16 (BT): 참고 3 [YAML · 이력] 창 내부 listVersions·restoreVersion 503 실패 안내 표시, 닫기 후 메인 배너 유지 및 재오픈 초기화', async ({ page }) => {
  const stratYaml = `version: "1.2"
metadata:
  name: 전략 R16 이력
  description: R16 BT 이력·복원 실패 테스트
  tags: []
strategy:
  id: strat_r16_hist
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 1d
`;
  let versionsMode: '503' | 'ok' = '503';
  let restoreMode: '503' = '503';

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    }
    if (api === '/api/strategies') {
      return reply({ strategies: [{ id: 'strat_r16_hist', name: '전략 R16 이력' }] });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string };
      return reply({ data: { source_hash: sha(payload.yaml_content ?? stratYaml), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/versions\/[^/]+\/restore$/.test(api)) {
      if (restoreMode === '503') {
        return reply({ success: false, message: '버전 복원 저장소 일시 오류 (503)' }, 503);
      }
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      if (versionsMode === '503') {
        return reply({ success: false, message: '버전 이력 조회 일시 오류 (503)' }, 503);
      }
      return reply({
        success: true,
        data: {
          versions: [
            { version_id: 'v_r16_1', saved_at: '2026-12-30 10:00 (R16 버전)', sha256: 'e'.repeat(64) },
          ],
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      return reply({
        success: true,
        data: {
          id: 'strat_r16_hist',
          storage_id: 'strat_r16_hist',
          name: '전략 R16 이력',
          yaml: stratYaml,
          source_sha256: sha(stratYaml),
          readonly: false,
          template: false,
        },
      });
    }
    return route.fallback();
  });

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_r16_hist&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(page.getByLabel('전략 이름')).toHaveValue('전략 R16 이력');

  const openYamlBtn = page.getByRole('button', { name: /YAML · 이력/ });
  const yamlDlg = page.locator('dialog[open]');

  // ① listVersions 503 failure -> shown inside yaml-dialog-error while dialog is open
  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('버전 이력 조회 일시 오류 (503)');
  await yamlDlg.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  // ② restoreVersion 503 failure -> dialog stays open and shows failure inside yaml-dialog-error
  versionsMode = 'ok';
  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toHaveCount(0);
  await expect(yamlDlg).toContainText('R16 버전');
  await yamlDlg.getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await expect(yamlDlg).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('버전 복원 저장소 일시 오류 (503)');

  // ③ Close dialog -> main editor role="alert" banner retains error; reopen clears yaml-dialog-error
  await yamlDlg.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await expect(
    page.getByRole('alert').filter({ hasText: '버전 복원 저장소 일시 오류 (503)' }),
  ).toBeVisible();

  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toHaveCount(0);
  await yamlDlg.getByRole('button', { name: '닫기', exact: true }).click();
});

test('R17 (BT): R16-MINOR-1 저장 후 이동 CAS 첫 시도 200 복원·참고 1 백그라운드 복원 시 B 오류 보존·참고 3 복원 422 상세·참고 4 늦은 이력 503 오류 병기', async ({ page }) => {
  test.setTimeout(90_000);
  const makeYaml = (id: string, name: string, value: number) => `version: "1.2"
metadata:
  name: ${name}
  description: R17 BT ${id}
  tags: []
strategy:
  id: ${id}
  category: trend
  builder_mode: stage_builder
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: 5, source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: ${value}
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 1d
`;
  const stratAInitial = makeYaml('strat_r17_a', '전략 R17A', 100);
  const stratARestored = makeYaml('strat_r17_a', '전략 R17A 복원본', 777);
  const stratBInitial = makeYaml('strat_r17_b', '전략 R17B', 200);
  const docs = new Map<string, string>([
    ['strat_r17_a', stratAInitial],
    ['strat_r17_b', stratBInitial],
  ]);

  const putLog: Array<{ id: string; status: number; expectedSha?: string | null; savedSha?: string }> = [];
  const restoreLog: Array<{ id: string; status: number; expectedSha?: string | null }> = [];
  let restore422ForId: string | null = null;

  // Barrier for holding restoreVersion on A (참고 1)
  let holdRestoreId: string | null = null;
  let restoreArrivedId: string | null = null;
  let releaseRestoreResolve: (() => void) | null = null;
  let holdRestorePromise: Promise<void> | null = null;
  const armHoldRestore = (id: string) => {
    holdRestoreId = id;
    restoreArrivedId = null;
    holdRestorePromise = new Promise<void>((r) => { releaseRestoreResolve = r; });
  };
  const releaseHoldRestore = () => {
    releaseRestoreResolve?.();
    holdRestoreId = null;
    releaseRestoreResolve = null;
    holdRestorePromise = null;
  };

  // Barrier for holding listVersions 503 (참고 4)
  let holdVersions503 = false;
  let versionsArrivedCount = 0;
  let releaseVersionsResolve: (() => void) | null = null;
  let holdVersionsPromise: Promise<void> | null = null;
  const armHoldVersions503 = () => {
    holdVersions503 = true;
    versionsArrivedCount = 0;
    holdVersionsPromise = new Promise<void>((r) => { releaseVersionsResolve = r; });
  };
  const releaseHoldVersions503 = () => {
    releaseVersionsResolve?.();
    holdVersions503 = false;
    releaseVersionsResolve = null;
    holdVersionsPromise = null;
  };

  const waitWithTimeout = (p: Promise<void> | null, ms: number) =>
    p ? Promise.race([p, new Promise<void>((r) => setTimeout(r, ms))]) : Promise.resolve();

  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/system/ops-session') return reply({ authenticated: true, required: false });
    if (api === '/api/strategy/signal-preview') {
      return reply({
        status: 'success',
        candles: [],
        indicators: [],
        signals: [],
        meta: { market: 'kr', symbol: '005930', timeframe: '1d', timezone: 'Asia/Seoul', bar_count: 0, truncated: false, warnings: [] },
      });
    }
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2026-06-30' } });
    if (api === '/api/candles/provider-bad-rows/summary') {
      return reply({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 });
    }
    if (api === '/api/strategies') {
      return reply({
        strategies: [...docs.entries()].map(([id, y]) => ({
          id,
          name: y.match(/name:\s*(.+)/)?.[1]?.trim() ?? id,
        })),
      });
    }
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()?.toString('utf8') ?? '';
      const y = extractMultipartField(body, 'file');
      const ctx = extractMultipartField(body, 'context') || '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(y), context_hash: sha(ctx), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (api === '/api/backtest/check') {
      const rawBody = req.postData() ?? '{}';
      const payload = req.postDataJSON() as { yaml_content?: string; strategy_id?: string };
      const y = payload.yaml_content ?? (payload.strategy_id ? docs.get(payload.strategy_id) ?? '' : '');
      return reply({ data: { source_hash: sha(y), context_hash: sha(rawBody), document: { valid: true }, execution: { target: 'rust', status: 'supported' } } });
    }
    if (/\/api\/strategies\/[^/]+\/versions\/[^/]+\/restore$/.test(api)) {
      const id = decodeURIComponent(api.split('/')[3] ?? '');
      const body = (req.postDataJSON() ?? {}) as { expected_sha256?: string | null };
      if (restore422ForId === id) {
        restoreLog.push({ id, status: 422, expectedSha: body.expected_sha256 ?? null });
        return reply(
          {
            success: false,
            message: '복원하려는 전략 내용을 확인해 주세요.',
            error_code: 'STRATEGY_DOCUMENT_INVALID',
            first_error: {
              code: 'STRATEGY_DOCUMENT_INVALID',
              path: 'strategy',
              message:
                'EXPRESSION_INVALID: strategy.graph.nodes[0] (expr_1).data.expression: UNKNOWN_POSITION_FIELD: position.profit',
            },
          },
          422,
        );
      }
      if (holdRestoreId === id && holdRestorePromise) {
        restoreArrivedId = id;
        await waitWithTimeout(holdRestorePromise, 8000);
      }
      const current = docs.get(id);
      if (current && (!body.expected_sha256 || body.expected_sha256 !== sha(current))) {
        restoreLog.push({ id, status: 409, expectedSha: body.expected_sha256 ?? null });
        return reply({ success: false, message: '다른 곳에서 바뀐 전략입니다. 다시 불러온 뒤 복원해 주세요.' }, 409);
      }
      const restoredYaml = id === 'strat_r17_a' ? stratARestored : makeYaml(id, `${id} 복원본`, 888);
      docs.set(id, restoredYaml);
      restoreLog.push({ id, status: 200, expectedSha: body.expected_sha256 ?? null });
      const name = restoredYaml.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
      return reply({
        success: true,
        data: {
          id,
          storage_id: id,
          name,
          yaml: restoredYaml,
          source_sha256: sha(restoredYaml),
          readonly: false,
          template: false,
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/versions$/.test(api)) {
      if (holdVersions503 && holdVersionsPromise) {
        versionsArrivedCount += 1;
        await waitWithTimeout(holdVersionsPromise, 8000);
        return reply({ success: false, message: '버전 이력 조회 일시 오류 (503)' }, 503);
      }
      return reply({
        success: true,
        data: {
          versions: [
            { version_id: 'v_r17_1', saved_at: '2026-12-30 11:00 (R17 버전)', sha256: 'a'.repeat(64) },
          ],
        },
      });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = decodeURIComponent(api.split('/').at(-2)!);
      if (req.method() === 'PUT') {
        const body = req.postDataJSON() as { yaml_content: string; expected_sha256?: string | null };
        const current = docs.get(id);
        if (current && body.expected_sha256 && body.expected_sha256 !== sha(current)) {
          putLog.push({ id, status: 409, expectedSha: body.expected_sha256 });
          return reply({ success: false, message: 'CAS 충돌 (409)' }, 409);
        }
        docs.set(id, body.yaml_content);
        const savedSha = sha(body.yaml_content);
        putLog.push({ id, status: 200, expectedSha: body.expected_sha256 ?? null, savedSha });
        const name = body.yaml_content.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
        return reply({
          success: true,
          data: { id, storage_id: id, name, yaml: body.yaml_content, source_sha256: savedSha, readonly: false, template: false },
        });
      }
      const yaml = docs.get(id) ?? '';
      const name = yaml.match(/name:\s*(.+)/)?.[1]?.trim() ?? id;
      return reply({
        success: true,
        data: { id, storage_id: id, name, yaml, source_sha256: sha(yaml), readonly: false, template: false },
      });
    }
    return route.fallback();
  });

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_r17_a&market=kr&symbol=005930`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  const tree = page.locator('[aria-label="내 전략 트리"]');
  const clickSidebar = async (label: string) => {
    await tree.locator('button.mr-tree-select', { hasText: label }).first().click();
  };
  const nameInput = page.getByLabel('전략 이름');
  const openYamlBtn = page.getByRole('button', { name: /YAML · 이력/ });
  const yamlDlg = page.locator('dialog[open]');
  const dirtyDlg = page.getByTestId('unsaved-changes-dialog');

  // --- ① R16-MINOR-1: Edit saved strategy -> [YAML · 이력] -> 이 버전 복원 -> 저장 후 이동 -> PUT 200 + restore 200 on first try (0 409s) ---
  await expect(nameInput).toHaveValue('전략 R17A');
  await nameInput.fill('전략 R17A 저장후복원 수정');
  await expect(page.getByText('저장 필요', { exact: true })).toBeVisible();

  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await expect(yamlDlg).toContainText('R17 버전');
  await yamlDlg.getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await expect(dirtyDlg).toBeVisible();
  await dirtyDlg.getByRole('button', { name: '저장 후 이동', exact: true }).click();

  await expect.poll(() => putLog.length).toBe(1);
  await expect.poll(() => restoreLog.length).toBe(1);
  expect(putLog[0].status).toBe(200);
  expect(restoreLog[0].status).toBe(200);
  expect(restoreLog[0].expectedSha).toBe(putLog[0].savedSha);
  expect(restoreLog.filter((r) => r.status === 409)).toHaveLength(0);
  await expect(nameInput).toHaveValue('전략 R17A 복원본');
  await expect(page.getByTestId('entry-formula-preview')).toContainText('777');
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  // --- ② 참고 1: Hold A restore -> close -> switch to B -> trigger B yaml-dialog-error -> release A restore 200 -> B's yaml-dialog-error stays visible ---
  armHoldRestore('strat_r17_a');
  const restoresBefore2 = restoreLog.length;
  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await yamlDlg.getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await expect.poll(() => restoreArrivedId).toBe('strat_r17_a');
  await yamlDlg.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  await clickSidebar('전략 R17B');
  await expect(nameInput).toHaveValue('전략 R17B');
  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await yamlDlg.getByLabel('전략 YAML').fill('version: "1.2"\nstrategy:\n  id: [broken');
  await yamlDlg.getByRole('button', { name: '흐름도에 반영', exact: true }).click();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('YAML 문법 오류');

  releaseHoldRestore();
  await expect.poll(() => restoreLog.length).toBe(restoresBefore2 + 1);
  expect(restoreLog.at(-1)?.status).toBe(200);
  await page.waitForTimeout(150);
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('YAML 문법 오류');
  await yamlDlg.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);

  // --- ③ 참고 3: BT restoreVersion 422 surfaces Korean guidance AND raw position.profit inside yaml-dialog-error ---
  restore422ForId = 'strat_r17_b';
  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await expect(yamlDlg).toContainText('R17 버전');
  await yamlDlg.getByRole('button', { name: '이 버전 복원', exact: true }).click();
  await expect(yamlDlg).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toBeVisible();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('지원하지 않는 포지션 항목(position.profit)');
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('position.profit');
  await yamlDlg.getByRole('button', { name: '닫기', exact: true }).click();
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  restore422ForId = null;

  // --- ④ 참고 4: Delayed listVersions 503 appends to existing YAML apply error instead of overwriting ---
  armHoldVersions503();
  await openYamlBtn.click();
  await expect(yamlDlg).toBeVisible();
  await expect.poll(() => versionsArrivedCount).toBe(1);
  await yamlDlg.getByLabel('전략 YAML').fill('version: "1.2"\nstrategy:\n  id: [broken');
  await yamlDlg.getByRole('button', { name: '흐름도에 반영', exact: true }).click();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('YAML 문법 오류');

  releaseHoldVersions503();
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('버전 이력 조회 일시 오류 (503)');
  await expect(yamlDlg.getByTestId('yaml-dialog-error')).toContainText('YAML 문법 오류');
  await yamlDlg.getByRole('button', { name: '닫기', exact: true }).click();
});
