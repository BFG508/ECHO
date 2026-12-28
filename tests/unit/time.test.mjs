import test from 'node:test';
import assert from 'node:assert/strict';
import { formatRemaining, startCountdown } from '../../app/dist/assets/ui/time.js';

test('formatRemaining handles singular, plural, and boundary values', () => {
  assert.equal(formatRemaining(-5), '0 seconds');
  assert.equal(formatRemaining(0), '0 seconds');
  assert.equal(formatRemaining(1), '1 second');
  assert.equal(formatRemaining(59), '59 seconds');
  assert.equal(formatRemaining(60), '1 minute 0 seconds');
  assert.equal(formatRemaining(61), '1 minute 1 second');
  assert.equal(formatRemaining(3600), '1 hour 0 minutes');
  assert.equal(formatRemaining(3660), '1 hour 1 minute');
  assert.equal(formatRemaining(86400), '1 day 0 hours');
  assert.equal(formatRemaining(90000), '1 day 1 hour');
});

test('startCountdown populates immediately even when element is detached and stops cleanly', async () => {
  const nowSeconds = Math.floor(Date.now() / 1000);
  const el = { textContent: '', isConnected: false };
  const stop = startCountdown(el, nowSeconds + 2);

  try {
    assert.match(el.textContent, /^[12] seconds?$/u);
    el.isConnected = true;
    await new Promise((resolve) => setTimeout(resolve, 1150));
    assert.ok(el.textContent === '1 second' || el.textContent === 'Expired');
  } finally {
    stop();
  }
});

test('startCountdown renders Expired immediately for past timestamps', () => {
  const el = { textContent: '', isConnected: true };
  const stop = startCountdown(el, Math.floor(Date.now() / 1000) - 10);
  assert.equal(el.textContent, 'Expired');
  stop();
});

test('startCountdown clears itself once element disconnects', async () => {
  const nowSeconds = Math.floor(Date.now() / 1000);
  const el = { textContent: '', isConnected: false };
  const stop = startCountdown(el, nowSeconds + 60);
  const initial = el.textContent;
  assert.ok(initial.length > 0);
  await new Promise((resolve) => setTimeout(resolve, 1100));
  assert.equal(el.textContent, initial);
  stop();
});
