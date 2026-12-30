import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { test, expect } from '../support/n13-offline';

const base = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:18317';
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const yaml = readFileSync(path.resolve(__dirname, '../../../apps/open-trading-api/backtester/kis_backtest/file/templates/momentum.kis.yaml'), 'utf8');
test.use({ actionTimeout: 10_000, launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH } });

test('초기 자본 0 입력 시 실행이 막히고 시장 전환 시 기본 자본으로 돌아온다', async ({ page }, info) => {
  await page.goto(`${base}/backtest/backtest`, { waitUntil: 'domcontentloaded' });
  const closePopovers = async () => {
    if ((await page.locator('.se-bt-popover').count()) > 0) {
      await page.keyboard.press('Escape');
      await expect(page.locator('.se-bt-popover')).toHaveCount(0);
    }
  };
  const openSettings = async () => {
    await closePopovers();
    await page.locator('[data-popover="settings"] > button').click();
  };
  const openStock = async () => {
    await closePopovers();
    await page.locator('[data-popover="stock"] > button').click();
  };
  const field = () => page.locator('#backtest-popover-settings .ds-field', { hasText: '초기 자본' }).locator('input');

  await openSettings();
  await expect(field()).toHaveValue('100000000');
  await field().fill('0');
  await expect(page.getByTestId(info.project.name === 'mobile-chromium' ? 'backtest-mobile-run-button' : 'backtest-run-button')).toBeDisabled();

  await openStock();
  await page.locator('#backtest-market').selectOption('us');
  await openSettings();
  await expect(field()).toHaveValue('100000');

  await openStock();
  await page.locator('#backtest-market').selectOption('kr');
  await openSettings();
  await expect(field()).toHaveValue('100000000');
});

test('전략을 열면 "전략을 열었습니다." 메시지가 유지된다', async ({ page, isMobile }) => {
  await page.route('**/*', async route => {
    const req = route.request(), api = new URL(req.url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    const reply = (json: unknown) => route.fulfill({ json });
    if (api === '/api/strategies') return reply({ strategies: [{ id: 'bt99_s', name: 'BT99 전략' }] });
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()!.toString();
      const source = body.match(/filename="[^"]+"\r\nContent-Type:[^\r]+\r\n\r\n([\s\S]*?)\r\n--/)![1];
      const ctx = body.match(/name="context"\r\n\r\n([^\r]*)/)?.[1] ?? '{}';
      return reply({ success: true, data: { valid: true, source_hash: sha(source), context_hash: sha(ctx), document: { valid: true }, execution: null } });
    }
    if (api === '/api/strategies/bt99_s/yaml') return reply({ success: true, data: { id: 'bt99_s', storage_id: 'bt99_s', name: 'BT99 전략', yaml, source_sha256: sha(yaml), readonly: false, template: false } });
    return route.fallback();
  });
  await page.goto(`${base}/backtest/strategies`);
  await expect(page).toHaveURL(/\/backtest\/backtest\?tab=design/);
  if (isMobile) {
    await page.locator('[data-popover="strategy"] > button').click();
    await page.getByTestId('backtest-strategy-select').selectOption('bt99_s');
  } else {
    await page.getByRole('complementary', { name: '백테스터 탐색' }).getByRole('button', { name: 'BT99 전략', exact: true }).click();
  }
  await expect(page.getByTestId('strategy-flow-editor')).toContainText('불러왔습니다.');
  await page.waitForTimeout(500);
  await expect(page.getByTestId('strategy-flow-editor')).toContainText('불러왔습니다.');
});

test('없는 경로는 한국어 404 화면과 복구 링크를 보여준다', async ({ page }) => {
  await page.goto(`${base}/backtest/non-existent-bt99-route`);
  await expect(page.getByRole('heading', { name: '페이지를 찾을 수 없습니다' })).toBeVisible();
  await expect(page.getByRole('link', { name: '백테스트로 이동' })).toHaveAttribute('href', '/backtest/backtest');
});

test('모바일에서 작업 영역 하단 여백이 고정 하단 바보다 크다', async ({ page, isMobile }) => {
  test.skip(!isMobile, '모바일 프로젝트 전용');
  await page.goto(`${base}/backtest/backtest`, { waitUntil: 'domcontentloaded' });
  const nav = page.getByRole('navigation', { name: '모바일 주요 탐색' });
  await expect(nav).toBeVisible();
  const navHeight = (await nav.boundingBox())!.height;
  const padding = await page.locator('.ds-backtest-workbench').evaluate(el => parseFloat(getComputedStyle(el).paddingBottom));
  expect(padding).toBeGreaterThan(navHeight);
});
