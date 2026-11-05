import { strict as assert } from 'node:assert';
import test from 'node:test';
import { getMasterStatus, getSymbolByCode, searchSymbols } from './symbols';
import { searchTargetSymbols } from './collection-targets';

test('symbol consumers use market input and preserve default domestic URLs', async () => {
  const original = globalThis.fetch;
  const calls: URL[] = [];
  globalThis.fetch = async input => {
    const url = new URL(String(input), 'http://test');
    calls.push(url);
    const item = { code: 'AAPL', name: '애플', exchange: 'NAS' };
    return Response.json(url.pathname.endsWith('/status') ? { total_count: 20, updated_at: '2026-11-05', needs_update: false } : url.pathname.endsWith('/search') ? { items: [item] } : { data: item });
  };
  try {
    assert.equal((await getSymbolByCode('AAPL', 'us'))?.exchange, 'nasdaq');
    assert.equal(calls.at(-1)?.pathname, '/api/symbols/AAPL');
    assert.equal(calls.at(-1)?.searchParams.get('market'), 'us');
    assert.equal((await searchSymbols('애플', 8, undefined, 'us')).items[0].exchange_name, 'NASDAQ');
    assert.equal((await getMasterStatus('us')).total_count, 20);
    assert.deepEqual(await searchTargetSymbols('us', 'AAPL'), [{ code: 'AAPL', name: '애플' }]);
    assert.equal(calls.at(-1)?.pathname, '/api/symbols/search');
    await getSymbolByCode('005930');
    assert.equal(calls.at(-1)?.search, '');
    await getMasterStatus();
    assert.equal(calls.at(-1)?.search, '');
  } finally { globalThis.fetch = original; }
});
