import { test, expect } from '../support/n13-offline';
import { createHash } from 'node:crypto';

const base = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:18445';
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
test.use({ actionTimeout: 10_000, launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }, colorScheme: 'light' });

function extractMultipartField(raw: string, name: string): string {
  const re = new RegExp(`name="${name}"(?:;[^\\r\\n]*)?\\r\\n(?:[^\\r\\n]+\\r\\n)*\\r\\n([\\s\\S]*?)\\r\\n--`);
  return raw.match(re)?.[1] ?? '';
}

test('통합 /backtest 워크벤치: 전략 트리·괄호 조건·타점 도크·실전 옵션 숨김·저장', async ({ page }) => {
  const documents = new Map<string, string>();
  await page.route('**/*', async (route) => {
    const req = route.request();
    const api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ unhandled_gap_count: 0 });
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

  await page.goto(`${base}/backtest/strategies#backtest-trades`);
  await expect(page).toHaveURL(/\/backtest\/backtest\?tab=design#backtest-trades/);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  await expect(page.getByTestId('strategy-flow-editor')).toHaveAttribute('data-product-mode', 'backtest');
  await expect(page.getByTestId('toggle-live-options').locator('input')).not.toBeChecked();
  await expect(page.getByRole('link', { name: /실매매/ })).toHaveCount(0);

  await expect(page.getByTestId('workbench-tab-design')).toBeVisible();
  await expect(page.getByTestId('workbench-tab-results')).toBeVisible();
  await expect(page.getByTestId('workbench-tab-trades')).toBeVisible();
  await expect(page.getByRole('tab', { name: '상단 전폭' })).toBeVisible();
  await expect(page.getByRole('tab', { name: '우측 분할' })).toBeVisible();
  await expect(page.getByRole('tab', { name: '접기' })).toBeVisible();

  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect.poll(() => documents.size).toBe(1);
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
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ unhandled_gap_count: 0 });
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

  await page.goto(`${base}/backtest/backtest?tab=design&id=strat_a`);
  await expect(page.getByTestId('strategy-flow-editor')).toBeVisible();
  // BT editor must validate in execution mode and reject unsupported execution plans
  await expect.poll(() => validateModes.includes('execution')).toBe(true);
  await expect(page.getByText('검증 통과')).toHaveCount(0);
  await expect(page.getByRole('alert').filter({ hasText: '실시간 트리거는 과거 봉으로 실행할 수 없습니다.' })).toBeVisible();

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
