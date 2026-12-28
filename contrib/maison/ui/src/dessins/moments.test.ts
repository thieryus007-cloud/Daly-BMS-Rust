import { expect, test } from 'vitest';
import { moments, total } from './moments';

const m = 60000;
test('moments soudés, bornés à la période', () => {
  const v = [[0, null], [10 * m, true], [20 * m, false], [21 * m, true], [30 * m, false], [50 * m, true]] as [number, unknown][];
  expect(moments(v, 0, 60 * m)).toEqual([[10 * m, 30 * m], [50 * m, 60 * m]]);
  expect(moments(v, 25 * m, 55 * m)).toEqual([[25 * m, 30 * m], [50 * m, 55 * m]]);
  expect(total(v, 0, 60 * m)).toBe(29 * m);
  expect(moments([], 0, m)).toEqual([]);
});
