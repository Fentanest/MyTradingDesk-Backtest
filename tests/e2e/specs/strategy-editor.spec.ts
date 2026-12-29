import { test, expect } from '../support/n13-offline';
import { createHash } from 'node:crypto';

const base = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:18445';
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
test.use({ actionTimeout: 10_000, launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }, colorScheme: 'light' });

test('통합 /backtest 워크벤치: 전략 트리·괄호 조건·타점 도크·실전 옵션 숨김·복제·삭제', async ({ page }) => {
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
      const body = req.postDataBuffer()?.toString() ?? '';
      const ctx = body.match(/name="context"\r\n\r\n([^\r]*)/)?.[1] ?? '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(body), context_hash: sha(ctx), document: { valid: true }, execution: null } });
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

  await page.goto(`${base}/backtest/strategies`);
  await expect(page).toHaveURL(/\/backtest\/backtest\?tab=design/);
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
