import { test, expect, artifactDir } from '../support/n13-offline';
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
const base = process.env.WEB_GATEWAY_URL ?? 'http://127.0.0.1:18445';
const shots = path.join(artifactDir, 'screenshots');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
test.use({ actionTimeout: 10_000, launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }, colorScheme: 'light' });
test('전략 목록의 긴 이름은 카드 안에 표시된다', async ({ page }, info) => {
  mkdirSync(shots, { recursive: true });
  const longName = '코스피 일봉 20이평 + 종목 일봉 돌파/15분 추세 확인 후 분할 진입 (Consecutive Moves)';
  const longStrategy = { id: 'long_name_preset', name: longName };
  await page.route('**/*', async route => {
    const api = new URL(route.request().url()).pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (api === '/api/strategies') return route.fulfill({ json: { strategies: [longStrategy, { id: 'custom_z', name: '하락 추세 전략' }, { id: 'custom_a', name: '가나다 전략' }, { id: 'custom_short', name: '시험 전략' }] } });
    if (api === '/api/files/templates') return route.fulfill({ json: { success: true, data: [longStrategy] } });
    if (api === '/api/candles/provider-bad-rows/summary') return route.fulfill({ json: { unhandled_gap_count: 0 } });
    return route.fallback();
  });
  await page.goto(`${base}/backtest/strategies`);
  const list = page.getByRole('complementary', { name: '전략 목록' });
  await expect(list.getByRole('button').filter({ hasText: longName }).first()).toBeVisible();
  await page.screenshot({ path: path.join(shots, `${info.project.name}-long-name-list.png`) });
  await expect(list.locator('.se-list-item').filter({ hasText: '내 전략' }).locator('span:first-child')).toHaveText(['가나다 전략', '시험 전략', '하락 추세 전략']);
  await expect(list.locator('.se-list-item').first()).toHaveAttribute('title', longName);
  await expect(list.getByRole('button').filter({ hasText: longName })).toHaveCount(2);
  // Check rendered text as well as button borders: nowrap text can overflow a fitting button.
  const overflowing = await list.evaluate(card => {
    const bounds = card.getBoundingClientRect();
    return [...card.querySelectorAll('button')].filter(button => {
      const range = document.createRange(); range.selectNodeContents(button);
      return [button.getBoundingClientRect(), ...range.getClientRects()].some(rect =>
        rect.left < bounds.left || rect.right > bounds.right);
    }).map(button => button.textContent);
  });
  expect(overflowing, '목록 버튼과 이름이 카드 경계 안에 있어야 한다').toEqual([]);
});
test('전략 작성·연결·저장·재열기·오류·내보내기', async ({ page, context }, info) => {
  test.setTimeout(90_000);
  mkdirSync(shots, { recursive: true });
  let documentError: { code: string; path: string; message: string } | null = null;
  const documents = new Map<string, string>(); let failSave = 0; let writes = 0; const runs: any[] = [], checks: any[] = [];
  await page.route('**/*', async route => {
    const req = route.request(), u = new URL(req.url()), api = u.pathname.replace(/^\/backtest(?=\/api\/)/, '');
    if (!api.startsWith('/api/')) return route.fallback();
    const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
    if (api === '/api/candles/provider-bad-rows/summary') return reply({ unhandled_gap_count: 0 });
    if (api === '/api/strategies') return reply({ strategies: [...documents.keys()].map(id => ({ id, name: '시험 전략' })) });
    if (api === '/api/files/templates') return reply({ success: true, data: [] });
    if (api === '/api/workspace/backtester/stocks') return reply({ status: 'success', data: { entries: [] } });
    if (api === '/api/backtest/jobs') return reply({ success: true, data: [] });
    if (api === '/api/backtest/confirmed-end-date') return reply({ data: { end_date: '2024-08-30' } });
    if (api === '/api/symbols/status') return reply({ needs_update: false });
    if (api.startsWith('/api/symbols/')) return reply({ code: api.split('/').at(-1), name: '예시 종목' });
    if (api === '/api/backtest/check') {
      const body = req.postDataJSON(); checks.push(body); const unsupported = body.yaml_content.includes("trigger: quote_tick");
      if (documentError) return reply({ data: { source_hash: sha(body.yaml_content), context_hash: sha(req.postData()!), document: { valid: false, first_error: documentError }, execution: null } });
      return reply({ data: { source_hash: sha(body.yaml_content), context_hash: sha(req.postData()!), document: { valid: true }, execution: { target: 'rust', status: unsupported ? 'unsupported' : 'supported', ...(unsupported ? { first_error: { code: 'HISTORICAL_EVENT_UNSUPPORTED', path: 'strategy.graph.entrypoints', message: 'HISTORICAL_EVENT_UNSUPPORTED: trigger quote_tick cannot be replayed' } } : {}) } } });
    }
    if (api === '/api/backtest/run') {
      const body = req.postDataJSON(); runs.push(body);
      // E28: advisory preflight does not block submission; the run endpoint rejects unsupported history.
      if (body.yaml_content?.includes('trigger: quote_tick')) return reply({ success: false, error_code: 'HISTORICAL_EVENT_UNSUPPORTED', message: '과거 캔들로 재현할 수 없는 실시간 조건입니다. 전략의 실행 조건을 확인해 주세요.' });
      return reply({ success: true, data: { run_id: 'bt-editor-mock', strategy_id: body.strategy_id ?? 'custom_yaml', strategy_name: '편집기 시험 결과', start_date: body.start_date, end_date: body.end_date, interval: body.interval, initial_capital: body.initial_capital, net_profit: 0, net_profit_percent: 0, input_settings: body, assumptions: { market: body.market, session: body.session, venue: body.venue, symbols: body.symbols, slippage: body.slippage ?? 0 }, metrics: { basic: {}, risk: {}, greeks: {}, volatility: {}, benchmark: {}, trading: {}, other: {} }, equity_curve: {}, trades: [], trades_count: 0 } });
    }
    if (api === '/api/files/validate') {
      const body = req.postDataBuffer()!.toString();
      const yaml = body.match(/filename="[^"]+"\r\nContent-Type:[^\r]+\r\n\r\n([\s\S]*?)\r\n--/)![1];
      const ctx = body.match(/name="context"\r\n\r\n([^\r]*)/)?.[1] ?? "{}";
      return reply({ success: true, data: { valid: true, source_hash: sha(yaml), context_hash: sha(ctx), document: { valid: true }, execution: null } });
    }
    if (/\/api\/strategies\/[^/]+\/yaml$/.test(api)) {
      const id = api.split('/').at(-2)!;
      if (req.method() === 'PUT') {
        writes++;
        if (failSave) return reply({ error: 'offline' }, failSave);
        const body = req.postDataJSON(); const previous = documents.get(id);
        if (previous && body.expected_sha256 !== sha(previous)) return reply({ error: 'conflict' }, 409);
        documents.set(id, body.yaml_content);
      }
      const yaml = documents.get(id)!;
      return reply({ success: true, data: { id, storage_id: id, name: '시험 전략', yaml, source_sha256: sha(yaml), readonly: false, template: false } });
    }
    return route.fallback();
  });
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.goto(`${base}/backtest/strategies`);
  await expect(page.getByRole('heading', { name: '전략 편집기', exact: true })).toBeVisible();
  expect(writes).toBe(0);
  const chooser = page.waitForEvent('filechooser');
  await page.getByRole('button', { name: 'YAML 파일 선택', exact: true }).click();
  await (await chooser).setFiles([]);
  await expect(page.getByLabel('YAML 파일 가져오기', { exact: true })).toHaveAttribute('type', 'file');
  await page.getByLabel('저장 이름 (영문·숫자·밑줄)').fill('ui_strategy');
  await page.getByRole('button', { name: '진입 조건', exact: true }).click();
  await page.getByRole('button', { name: '빈 조건 직접 추가', exact: true }).click();
  await page.getByText('캔들 기준', { exact: true }).click();
  await page.getByLabel('조건 봉 종류', { exact: true }).selectOption('15m');
  await page.getByRole('button', { name: '청산 조건', exact: true }).click();
  await page.getByRole('button', { name: '빈 조건 직접 추가', exact: true }).click();
  await page.getByRole('button', { name: '매개변수·상태', exact: true }).click();
  await page.getByRole('button', { name: /매개변수\s?추가/ }).click();
  await page.getByLabel('참조 이름', { exact: true }).fill('threshold');
  await page.getByLabel('기본값 1', { exact: true }).fill('25');
  await page.getByRole('button', { name: /매개변수\s?추가/ }).click();
  await page.getByLabel('참조 이름', { exact: true }).last().fill('enabled');
  await page.getByRole('combobox', { name: '유형', exact: true }).last().selectOption('boolean');
  await page.getByLabel('기본값 2', { exact: true }).fill('true');
  await page.getByRole('button', { name: /매개변수\s?추가/ }).click();
  await page.getByLabel('참조 이름', { exact: true }).last().fill('source');
  await page.getByRole('combobox', { name: '유형', exact: true }).last().selectOption('select');
  await page.getByLabel('기본값 3', { exact: true }).fill('close');
  await page.getByRole('textbox', { name: '선택 목록 (JSON)', exact: true }).fill('[{"value":"close","label":"종가"}]');
  await page.getByRole('button', { name: '위험 관리', exact: true }).click();
  await page.getByRole('switch', { name: /^손절 (비)?활성화됨$/ }).setChecked(true);
  await page.getByLabel('손절 퍼센트 값', { exact: true }).fill('6');
  await page.getByRole('button', { name: '노드·연결', exact: true }).click();
  await page.getByRole('button', { name: '노드 편집으로 전환', exact: true }).click();
  await page.getByRole('button', { name: '노드 추가', exact: true }).click();
  await page.getByLabel('비교·논리·수학 조건식').fill('close > $threshold and close / open > 1.01');
  const nodeId = await page.getByRole('combobox', { name: '편집할 노드', exact: true }).inputValue();
  await page.getByRole('button', { name: '연결 추가', exact: true }).click();
  await page.getByRole('combobox', { name: '도착', exact: true }).last().selectOption(nodeId);
  await page.getByRole('button', { name: '연결 추가', exact: true }).click();
  await page.getByRole('combobox', { name: '출발', exact: true }).last().selectOption(nodeId);
  await page.getByRole('combobox', { name: '도착', exact: true }).last().selectOption('action_buy');
  await page.getByRole('combobox', { name: '분기', exact: true }).last().selectOption('true');
  await page.screenshot({ path: path.join(shots, `${info.project.name}-nodes.png`) });
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: '저장됨' })).toBeVisible();
  let saved = documents.get('ui_strategy')!;
  writeFileSync(path.join(shots, `${info.project.name}-representative.kis.yaml`), saved);
  expect(saved).toContain('threshold'); expect(saved).toContain('15m'); expect(saved).toContain('stop_loss'); expect(saved).toContain('branch:');
  await page.reload();
  await page.getByRole('button', { name: '시험 전략', exact: true }).click();
  await page.getByRole('button', { name: '저장하지 않고 이동', exact: true }).click();
  await expect(page.getByLabel('저장 이름 (영문·숫자·밑줄)')).toHaveValue('ui_strategy');
  await page.getByText('YAML 보기·붙여넣기·내보내기', { exact: true }).click();
  await expect(page.getByRole('textbox', { name: '전략 YAML', exact: true })).toHaveValue(saved);
  await page.getByRole('textbox', { name: '전략 YAML', exact: true }).fill(saved + '\n# raw edit\n');
  await page.getByRole('button', { name: 'YAML 적용', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: '수정 중' })).toBeVisible();
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: '저장됨' })).toBeVisible();
  saved = documents.get('ui_strategy')!;

  await page.getByRole('button', { name: 'YAML 복사', exact: true }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(saved);
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: '파일 내보내기', exact: true }).click();
  expect((await download).suggestedFilename()).toBe('ui_strategy.kis.yaml');
  await page.getByRole('textbox', { name: '전략 YAML', exact: true }).fill('version: [');
  await page.getByRole('button', { name: 'YAML 적용', exact: true }).click();
  await expect(page.locator('.se-error')).toContainText('전략 파일 형식');
  await page.screenshot({ path: path.join(shots, `${info.project.name}-invalid.png`) });
  await page.getByRole('button', { name: 'YAML 수정 취소', exact: true }).click();
  await expect(page.getByRole('textbox', { name: '전략 YAML', exact: true })).toHaveValue(saved);
  await page.getByRole('button', { name: '전략 정보', exact: true }).click();
  await page.getByLabel('저장 이름 (영문·숫자·밑줄)').fill('ui_changed');
  failSave = 503; await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.locator('.se-error')).toContainText('저장하지 못했습니다');
  await page.screenshot({ path: path.join(shots, `${info.project.name}-save-failed.png`) });
  failSave = 409; await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.locator('.se-error')).toContainText('다른 곳에서 바뀌었거나');
  const conflict = await page.locator('.se-error').boundingBox();
  const list = await page.getByRole('complementary', { name: '전략 목록' }).boundingBox();
  expect(list!.y - (conflict!.y + conflict!.height)).toBeGreaterThanOrEqual(16);
  await page.screenshot({ path: path.join(shots, `${info.project.name}-conflict.png`) });
  await expect(page.getByLabel('저장 이름 (영문·숫자·밑줄)')).toHaveValue('ui_changed');
  failSave = 0; await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: '저장됨' })).toBeVisible();
  await expect(page.locator('.se-status')).toHaveText('저장됨 · 전략을 저장했습니다.');
  const nameLabel = page.locator('label[for=strategy-name]');
  const nameBox = await nameLabel.boundingBox(), requiredBox = await nameLabel.locator('span').boundingBox();
  expect(requiredBox!.y - nameBox!.y).toBeLessThan(6);
  await page.screenshot({ path: path.join(shots, `${info.project.name}-editor.png`) });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.getByRole('button', { name: '이 전략으로 백테스트', exact: true }).click();
  await expect(page).toHaveURL(/\/backtest\/backtest$/);
  expect(runs).toHaveLength(0);
  expect(await page.evaluate(() => sessionStorage.getItem('backtest:strategy-handoff:v1'))).toBeNull();
  const transferred = documents.get('ui_changed')!;
  for (const market of ['kr', 'us']) {
    await page.locator('#backtest-market').selectOption(market);
    await page.getByTestId(`backtest-quick-stock-${market === 'kr' ? '005930' : 'AAPL'}`).click();
    await page.locator('input[type=date]').first().fill('2024-05-01');
    await page.getByTestId('backtest-end-date').fill('2024-08-30');
    await page.getByLabel('증권사', { exact: true }).selectOption('kis_bankis');
    await page.getByRole('spinbutton', { name: 'threshold', exact: true }).fill('26');
    await page.getByRole('combobox', { name: 'enabled', exact: true }).selectOption('false');
    await page.getByRole('combobox', { name: 'source', exact: true }).fill('open');
    if (market === 'us') {
      await expect(page.getByRole('button', { name: '이전 실행 결과 보기 · 편집기 시험 결과', exact: true })).toBeVisible();
      await expect(page.getByTestId('backtest-result-header')).toHaveCount(0);
      await expect(page.getByTestId('backtest-trades-section')).toBeHidden();
    }
    await page.screenshot({ path: path.join(shots, `${info.project.name}-${market}-handoff-settings.png`) });
    if (market === 'us') {
      await page.getByRole('button', { name: '이전 실행 결과 보기 · 편집기 시험 결과', exact: true }).click();
      await expect(page.getByTestId('backtest-result-header')).toContainText('국내 주식');
      await expect(page.getByTestId('backtest-trades-section')).toBeVisible();
      expect(runs).toHaveLength(1);
      await page.getByRole('spinbutton', { name: 'threshold', exact: true }).fill('27');
      await expect(page.getByRole('button', { name: '이전 실행 결과 보기 · 편집기 시험 결과', exact: true })).toBeVisible();
      await (info.project.name === 'mobile-chromium' ? page.getByTestId('backtest-mobile-result-button') : page.getByTestId('backtest-desktop-run-feedback').getByRole('button', { name: '결과 보기', exact: true })).click();
      await expect(page.getByTestId('backtest-result-header')).toContainText('국내 주식');
      await page.getByRole('spinbutton', { name: 'threshold', exact: true }).fill('26');
    }
    const runButton = page.getByTestId(info.project.name === 'mobile-chromium' ? 'backtest-mobile-run-button' : 'backtest-run-button');
    await runButton.click();
    await expect(page.getByTestId('backtest-result-header')).toContainText('편집기 시험 결과');
    const run = runs.at(-1), check = checks.findLast(c => c.market === market && c.param_overrides?.threshold === 26 && c.param_overrides?.source === 'open');
    expect(run.yaml_content).toBe(transferred); expect(run.param_overrides).toEqual({ threshold: 26, enabled: false, source: 'open' }); expect(check.param_overrides).toEqual(run.param_overrides);
    await page.getByTestId('backtest-result-header').scrollIntoViewIfNeeded();
    await page.screenshot({ path: path.join(shots, `${info.project.name}-${market}-result.png`) });
  }
  const count = runs.length;
  const live = transferred.replaceAll('trigger: bar_close', 'trigger: quote_tick');
  await page.locator('input[type=file]').setInputFiles({ name: 'live-only.yaml', mimeType: 'application/yaml', buffer: Buffer.from(live) });
  await expect(page.getByText('업로드한 전략 파일을 사용합니다.', { exact: true })).toBeVisible();
  await page.getByRole('spinbutton', { name: 'threshold', exact: true }).fill('27');
  await page.getByTestId(info.project.name === 'mobile-chromium' ? 'backtest-mobile-run-button' : 'backtest-run-button').click();
  await expect(page.getByTestId('backtest-input-error')).toContainText('과거');
  expect(runs).toHaveLength(count + 1);
  expect(runs.at(-1).yaml_content).toBe(live);
  await page.getByRole('heading', { name: '백테스트 실행', exact: true }).scrollIntoViewIfNeeded();
  await expect(page.getByTestId('backtest-input-error')).toBeInViewport();
  const alert = await page.getByTestId('backtest-input-error').boundingBox();
  const grid = await page.locator('.ds-backtest-grid').boundingBox();
  expect(grid!.y - (alert!.y + alert!.height)).toBeGreaterThanOrEqual(16);
  await page.getByText('오류 상세', { exact: true }).click();
  const detail = page.locator('details').filter({ has: page.getByText('오류 상세', { exact: true }) });
  await expect(detail.locator('li')).toContainText('평가 시점 · 실시간 사건을 사용하는 조건입니다.');
  await expect(detail.locator('li')).toContainText('봉 마감');
  await expect(detail.locator('pre')).toBeHidden();
  await page.getByText('오류 상세', { exact: true }).scrollIntoViewIfNeeded();
  await page.screenshot({ path: path.join(shots, `${info.project.name}-historical-refusal.png`) });
  await detail.getByText('기술 정보 보기', { exact: true }).click();
  await expect(detail.locator('pre')).toBeVisible();
  await expect(detail.locator('pre')).toContainText('HISTORICAL_EVENT_UNSUPPORTED');
  await expect(detail.locator('pre')).toContainText('strategy.graph.entrypoints');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.screenshot({ path: path.join(shots, `${info.project.name}-historical-technical.png`) });
  await detail.getByText('기술 정보 보기', { exact: true }).click();
  // An unfamiliar code and English backend message stay in the technical fold too.
  documentError = { code: 'FUTURE_RULE', path: 'metadata.name', message: 'FUTURE_RULE: metadata.name: internal English detail' };
  await page.getByRole('spinbutton', { name: 'threshold', exact: true }).fill('28');
  await expect(detail.locator('li')).toContainText('전략 정보의 전략 이름');
  await page.getByText('오류 상세', { exact: true }).click();
  await expect(detail.locator('li')).toBeVisible();
  await expect(detail.locator('li')).toContainText('편집기에서 해당 조건과 입력값을 확인해 주세요.');
  await expect(detail.locator('li')).not.toContainText(/FUTURE_RULE|metadata.name|internal English/);
  await expect(detail.locator('pre')).toBeHidden();
  await detail.getByText('기술 정보 보기', { exact: true }).click();
  await expect(detail.locator('pre')).toContainText(documentError.message);
  expect(runs).toHaveLength(count + 1);
  expect(runs.at(-1).yaml_content).toBe(live);

});
