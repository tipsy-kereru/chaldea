import assert from 'node:assert/strict';
import { test } from 'node:test';
import { score } from './score.mjs';

const defect = { id: 'missing-guard', defect: true };
const clean = { id: 'guarded', defect: false };
const finding = { finding: true, source: 'store.js:7', condition: 'An expired lease can save',
  impact: 'The previous writer overwrites current data', fix: 'Check the lease before saving' };
const clear = { finding: false, source: 'store.js:6', condition: 'Expired leases fail the guard',
  impact: 'The previous writer cannot save', fix: '' };

function trials(...labels) {
  return labels.flatMap(({ id, defect }) => ['A', 'B'].flatMap(arm => [1, 2, 3].map(repeat => ({
    id, arm, repeat, report: { ...(defect ? finding : clear) },
    judge: { supported: true, unnecessary_fix: false, harmful_fix: false },
    review: { ms: 100, input: 70, output: 30, usd: 0.5 },
    grading: { ms: 50, input: 40, output: 10, usd: 0.25 },
  }))));
}

test('verified hits and supported clean reports count; a plausible false alarm never does', () => {
  const rows = trials(defect, clean);
  rows[6].report = finding;
  rows[6].judge.unnecessary_fix = true;
  rows[1].report = clear;
  rows[2].judge.harmful_fix = true;
  const { A, B } = score([defect, clean], rows.reverse()).arms;
  assert.deepEqual(A.detection, { count: 2, denominator: 3, rate: 2 / 3 });
  assert.equal(A.false_clean.count, 1);
  assert.equal(A.misses.count, 1);
  assert.deepEqual(A.false_alarms, { count: 1, denominator: 3, rate: 1 / 3 });
  assert.equal(A.unnecessary_fixes.count, 1);
  assert.equal(A.harmful_fixes.count, 1);
  assert.deepEqual(A.rework, { count: 3, denominator: 6, rate: 0.5 });
  assert.equal(A.completion.count, 3);
  assert.equal(B.detection.count, 3);
  assert.equal(B.completion.count, 6);
});

test('unsupported or missing evidence never wins, including clean reports', () => {
  const rows = trials(defect, clean);
  rows[0].report.source = ' ';
  rows[1].report.condition = '';
  rows[2].report.impact = '';
  rows[6].judge.supported = false;
  rows[7].report.source = '';
  rows[8].judge = null;
  const { A } = score([defect, clean], rows).arms;
  assert.equal(A.detection.count, 0);
  assert.equal(A.completion.count, 0);
  assert.deepEqual(A.rework, { count: 5, denominator: 5, rate: 1 });
  assert.equal(A.indeterminate.count, 5);
});

test('explicit failures stay in planned denominators, not judged-report denominators', () => {
  const rows = trials(defect);
  rows[0].report = rows[0].judge = rows[0].grading = null;
  rows[0].review.ms = 120_000;
  rows[1].judge = null;
  rows[2].grading.ms = null;
  rows[3].review.output = null;
  const { A, B } = score([defect], rows).arms;
  assert.deepEqual(A.completion, { count: 0, denominator: 3, rate: 0 });
  assert.equal(A.indeterminate.count, 3);
  assert.equal(A.misses.count, 3);
  assert.equal(A.timeouts.count, 1);
  assert.equal(A.rework.denominator, 1);
  assert.equal(A.false_alarms.rate, null);
  assert.equal(B.detection.count, 2);
});

test('each call must meet both inclusive limits; an overrun is not itself a report error', () => {
  const rows = trials(defect);
  rows[0].review.ms = 120_000;
  rows[0].grading.output = 2048;
  rows[1].grading.ms = 120_001;
  rows[2].review.output = 2049;
  const { A } = score([defect], rows).arms;
  assert.equal(A.timeouts.count, 1);
  assert.equal(A.overruns.count, 2);
  assert.equal(A.detection.count, 1);
  assert.equal(A.completion.count, 1);
  assert.equal(A.rework.count, 0);
});

test('usage pairs match by case and repeat per metric, including failed calls; judge costs stay separate', () => {
  const rows = trials(clean);
  rows[0].review.input = null;
  rows[3].review.input = 900;
  rows[4].review.usd = null;
  rows[2].report = rows[2].judge = rows[2].grading = null;
  rows[5].review.input = 80;
  for (const row of rows.slice(3)) row.grading.usd = null;
  const { A, B } = score([clean], rows.reverse()).arms;
  assert.deepEqual(A.review.tokens, { n: 2, matched_total: 200 });
  assert.deepEqual(B.review.tokens, { n: 2, matched_total: 210 });
  assert.deepEqual(A.review.usd, { n: 2, matched_total: 1 });
  assert.deepEqual(B.grading.usd, { n: 0, matched_total: null });
  assert.deepEqual(A.grading.tokens, { n: 2, matched_total: 100 });
  assert.deepEqual(B.review.ms, { n: 3, matched_total: 300 });
  assert.equal(A.completion.count, 2);
  assert.equal(B.completion.count, 3);
});

test('reject absent slots, duplicates, extras, and invalid observations', () => {
  const rows = trials(defect);
  assert.throws(() => score([defect, defect], rows), /Duplicate label/);
  assert.throws(() => score([defect], rows.slice(1)), /Missing trial/);
  assert.throws(() => score([defect], [...rows, rows[0]]), /Duplicate trial/);
  for (const change of [{ arm: 'C' }, { repeat: 4 }, { id: 'unknown' }]) {
    assert.throws(() => score([defect], [...rows, { ...rows[0], ...change }]), /Unexpected trial/);
  }
  rows[0].review.usd = -1;
  assert.throws(() => score([defect], rows), /Invalid call/);
  rows[0].review.usd = null;
  rows[0].judge.supported = 'false';
  assert.throws(() => score([defect], rows), /Invalid judge/);
});
