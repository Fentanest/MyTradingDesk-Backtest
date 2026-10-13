import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';

test('N14-D LS physical-attempt fixture survives the TypeScript consumer', () => {
  const schema = JSON.parse(readFileSync(new URL('../../../../../contracts/ls-execute-request.schema.json', import.meta.url), 'utf8'));
  const fixture = JSON.parse(readFileSync(new URL('../../../../../contracts/fixtures/ls-execute-physical-cap.json', import.meta.url), 'utf8')) as {
    tr: string; max_physical_attempts: number; body: Record<string, unknown>;
  };
  const roundTrip = JSON.parse(JSON.stringify(fixture));
  assert.equal(roundTrip.tr, 'g3204');
  assert.equal(roundTrip.max_physical_attempts, 1);
  assert.equal(schema.properties.max_physical_attempts.minimum, 1);
  assert.equal(schema.properties.max_physical_attempts.maximum, 3);
  assert.deepEqual(roundTrip.body, fixture.body);
});
