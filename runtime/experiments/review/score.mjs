const repeats = 3;
const maxMs = 120_000;
const maxOutput = 2048;

function pairTrials(labels, trials) {
  if (!Array.isArray(labels) || !labels.length || !Array.isArray(trials)) {
    throw new TypeError('Expected nonempty labels and a trial array');
  }
  const cases = new Map();
  for (const { id, defect } of labels) {
    if (typeof id !== 'string' || !id.trim() || id !== id.trim() || typeof defect !== 'boolean') {
      throw new TypeError('Invalid case label');
    }
    if (cases.has(id)) throw new Error(`Duplicate label: ${id}`);
    cases.set(id, Array.from({ length: repeats }, () => ({ defect })));
  }
  for (const trial of trials) {
    const { id, repeat, arm } = trial;
    if (!cases.has(id) || !Number.isInteger(repeat) || repeat < 1 || repeat > repeats ||
        (arm !== 'A' && arm !== 'B')) throw new Error('Unexpected trial identity');
    const pair = cases.get(id)[repeat - 1];
    if (pair[arm]) throw new Error(`Duplicate trial: ${id}/${repeat}/${arm}`);
    pair[arm] = trial;
  }
  if (trials.length !== labels.length * repeats * 2) {
    throw new Error('Missing trial: supply both arms for all three repeats, including failed attempts');
  }
  return cases;
}

function usage(call, answered) {
  const { ms, input, output, usd } = call;
  if ((ms !== null && (!Number.isFinite(ms) || ms < 0)) ||
      (usd !== null && (!Number.isFinite(usd) || usd < 0)) ||
      (input !== null && (!Number.isSafeInteger(input) || input < 0)) ||
      (output !== null && (!Number.isSafeInteger(output) || output < 0))) {
    throw new TypeError('Invalid call measurement');
  }
  const tokens = input === null || output === null ? null : input + output;
  if (tokens !== null && !Number.isSafeInteger(tokens)) throw new RangeError('Token overflow');
  // A response at the deadline is allowed. A missing response at the deadline timed out.
  return { ms, tokens, usd, measured: ms !== null && output !== null,
    timeout: ms > maxMs || (!answered && ms === maxMs), overrun: ms > maxMs || output > maxOutput };
}

function assess(defect, { report, judge, review, grading }) {
  if (report !== null && (typeof report.finding !== 'boolean' || typeof report.source !== 'string' ||
      typeof report.condition !== 'string' || typeof report.impact !== 'string' || typeof report.fix !== 'string')) {
    throw new TypeError('Invalid review report');
  }
  if (judge !== null && (typeof judge.supported !== 'boolean' ||
      typeof judge.unnecessary_fix !== 'boolean' || typeof judge.harmful_fix !== 'boolean')) {
    throw new TypeError('Invalid judge verdict');
  }
  const reviewed = usage(review, report !== null);
  const graded = grading === null ? null : usage(grading, judge !== null);
  const judged = report !== null && judge !== null;
  const evidence = report && report.source.trim() && report.condition.trim() && report.impact.trim();
  const indeterminate = !judged || !evidence || !reviewed.measured || !graded?.measured;
  const overrun = reviewed.overrun || graded?.overrun;
  const correct = judged && evidence && judge.supported && report.finding === defect;
  const valid = correct && !indeterminate && !overrun;
  const badFix = judged && (judge.unnecessary_fix || judge.harmful_fix);
  return { defect, judged, hit: defect && valid, falseClean: defect && report?.finding === false,
    falseAlarm: !defect && report?.finding === true, unnecessary: judged && judge.unnecessary_fix,
    harmful: judged && judge.harmful_fix, rework: judged && (!correct || badFix),
    complete: valid && !badFix, indeterminate, timeout: reviewed.timeout || graded?.timeout,
    overrun, review: reviewed, grading: graded };
}

function matched(rows, other, call, field) {
  let n = 0;
  let total = 0;
  for (let i = 0; i < rows.length; i++) {
    const value = rows[i][call]?.[field];
    if (value == null || other[i][call]?.[field] == null) continue;
    n++;
    total += value;
  }
  if (!Number.isFinite(total) || (field === 'tokens' && !Number.isSafeInteger(total))) {
    throw new RangeError(`Overflow in ${call} ${field}`);
  }
  return { n, matched_total: n ? total : null };
}

function summarize(rows, other) {
  function rate(event, eligible) {
    let count = 0;
    let denominator = 0;
    for (const row of rows) {
      if (eligible && !eligible(row)) continue;
      denominator++;
      if (event(row)) count++;
    }
    return { count, denominator, rate: denominator ? count / denominator : null };
  }
  function costs(call) {
    return { tokens: matched(rows, other, call, 'tokens'), usd: matched(rows, other, call, 'usd'),
      ms: matched(rows, other, call, 'ms') };
  }
  const defective = row => row.defect;
  const judged = row => row.judged;
  return {
    attempts: rows.length,
    detection: rate(row => row.hit, defective),
    misses: rate(row => !row.hit, defective),
    false_clean: rate(row => row.falseClean, defective),
    false_alarms: rate(row => row.falseAlarm, row => !row.defect),
    unnecessary_fixes: rate(row => row.unnecessary, judged),
    harmful_fixes: rate(row => row.harmful, judged),
    rework: rate(row => row.rework, judged),
    completion: rate(row => row.complete),
    indeterminate: rate(row => row.indeterminate),
    timeouts: rate(row => row.timeout),
    overruns: rate(row => row.overrun),
    review: costs('review'),
    grading: costs('grading'),
  };
}

export function score(labels, trials) {
  const a = [], b = [];
  for (const pairs of pairTrials(labels, trials).values()) {
    for (const { defect, A, B } of pairs) {
      a.push(assess(defect, A));
      b.push(assess(defect, B));
    }
  }
  return { arms: { A: summarize(a, b), B: summarize(b, a) } };
}
