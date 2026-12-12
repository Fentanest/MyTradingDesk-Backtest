import { strict as assert } from 'node:assert';
import test from 'node:test';
import {
  chunkSymbolsByLength, fetchConfirmedEndDateChunked, paginateTrades, resolveGridParamLabel,
} from './backtest-workbench-helpers';

const codes = Array.from({ length: 50 }, (_, i) => String(100000 + i));

test('chunkSymbolsByLength keeps every chunk within 256 chars and loses nothing', () => {
  assert.ok(codes.join(',').length > 256);
  const chunks = chunkSymbolsByLength(codes);
  assert.ok(chunks.length > 1);
  for (const chunk of chunks) assert.ok(chunk.join(',').length <= 256);
  assert.deepEqual(chunks.flat(), codes);
});

test('fetchConfirmedEndDateChunked returns earliest date, null if any chunk is null', async () => {
  const dates = ['2026-09-05', '2026-09-01', '2026-09-03'];
  const three = Array.from({ length: 80 }, (_, i) => String(200000 + i));
  let calls = 0;
  const fetcher = async () => ({ data: { end_date: dates[calls++] } });
  assert.equal(await fetchConfirmedEndDateChunked(three, { interval: 'D' }, fetcher), '2026-09-01');
  assert.equal(calls, 3);
  let n = 0;
  const withNull = async () => ({ data: { end_date: n++ === 1 ? null : '2026-09-05' } });
  assert.equal(await fetchConfirmedEndDateChunked(three, {}, withNull), null);
});

test('paginateTrades slices 250 trades into 3 pages and clamps', () => {
  const trades = Array.from({ length: 250 }, (_, i) => i);
  const p0 = paginateTrades(trades, 0);
  assert.equal(p0.totalPages, 3);
  assert.equal(p0.items.length, 100);
  assert.equal(paginateTrades(trades, 1).items[0], 100);
  const p2 = paginateTrades(trades, 2);
  assert.deepEqual([p2.items.length, p2.startIndex, p2.endIndex], [50, 200, 250]);
  assert.equal(paginateTrades(trades, 9).page, 2);
  assert.equal(paginateTrades(trades, -3).page, 0);
});

test('resolveGridParamLabel prefers strategy_id over duplicate names', () => {
  const strategies = [
    { id: 'a', name: '같은이름', params: { x: { label: '첫째' } } },
    { id: 'b', name: '같은이름', params: { x: { label: '둘째' } } },
  ];
  assert.equal(resolveGridParamLabel(strategies, 'b', '같은이름', 'x'), '둘째');
  assert.equal(resolveGridParamLabel(strategies, undefined, '같은이름', 'x'), '첫째');
  assert.equal(resolveGridParamLabel(strategies, 'b', '같은이름', 'y'), 'y');
});
