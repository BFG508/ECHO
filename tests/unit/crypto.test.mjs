import test from 'node:test';
import assert from 'node:assert/strict';
import { base64UrlToBytes } from '../../app/dist/assets/crypto/base64.js';
import {
  decryptEcho,
  deriveAccessToken,
  encodedPayloadByteLength,
  encryptEcho,
  formatShareFragment,
  maxPlaintextBytes,
  parseShareFragment,
} from '../../app/dist/assets/crypto/echoCrypto.js';

if (globalThis.btoa === undefined) {
  globalThis.btoa = (value) => Buffer.from(value, 'binary').toString('base64');
}
if (globalThis.atob === undefined) {
  globalThis.atob = (value) => Buffer.from(value, 'base64').toString('binary');
}

function mutateBase64Url(value) {
  const first = value[0];
  const replacement = first === 'A' ? 'B' : 'A';
  return replacement + value.slice(1);
}

// Multi-script sample strings intentionally verify UTF-8 preservation across scripts.
function randomMessage(index) {
  const pieces = [
    'ASCII text',
    'áéíóú ñ ç',
    '秘密のメッセージ',
    'مرحبا بالعالم',
    '👋🔐🔥',
    'line one\nline two\nline three',
    '\u0000 is represented safely inside JSON',
  ];
  return `${index}:${pieces[index % pieces.length]}:${'x'.repeat(index % 97)}`;
}

test('encrypt/decrypt round trip preserves Unicode', async () => {
  const encrypted = await encryptEcho('Hello, ECHO 👋 — confidential');
  const decrypted = await decryptEcho(encrypted.id, encrypted.key, encrypted.iv, encrypted.ciphertext);
  assert.equal(decrypted, 'Hello, ECHO 👋 — confidential');
  assert.equal(encrypted.id.length, 22);
  assert.equal(encrypted.key.length, 43);
  assert.equal(encrypted.accessToken.length, 43);
  assert.equal(encrypted.accessTokenHash.length, 43);
  assert.equal(await deriveAccessToken(encrypted.id, encrypted.key), encrypted.accessToken);
});

test('wrong AES key fails authentication', async () => {
  const first = await encryptEcho('secret');
  const second = await encryptEcho('different key');
  assert.notEqual(await deriveAccessToken(first.id, second.key), first.accessToken);
  await assert.rejects(
    decryptEcho(first.id, second.key, first.iv, first.ciphertext),
    /Unable to decrypt/u,
  );
});

test('AAD binds ciphertext to its echo id', async () => {
  const first = await encryptEcho('secret');
  const other = await encryptEcho('other');
  await assert.rejects(
    decryptEcho(other.id, first.key, first.iv, first.ciphertext),
    /Unable to decrypt/u,
  );
});

test('share fragment round trips and malformed fragments are rejected', async () => {
  const encrypted = await encryptEcho('share me');
  const secrets = { id: encrypted.id, key: encrypted.key };
  const fragment = formatShareFragment(secrets);
  assert.deepEqual(parseShareFragment(fragment), secrets);
  assert.equal(parseShareFragment('#/open/not-valid'), null);
  assert.equal(parseShareFragment(fragment + 'x'), null);
});

test('randomized round trips preserve 200 varied messages', async () => {
  for (let index = 0; index < 200; index += 1) {
    const message = randomMessage(index);
    const encrypted = await encryptEcho(message);
    assert.equal(
      await decryptEcho(encrypted.id, encrypted.key, encrypted.iv, encrypted.ciphertext),
      message,
    );
  }
});

test('tampering with ciphertext, IV, id, or key is rejected', async () => {
  const encrypted = await encryptEcho('tamper resistant');
  const other = await encryptEcho('other');

  await assert.rejects(
    decryptEcho(encrypted.id, encrypted.key, encrypted.iv, mutateBase64Url(encrypted.ciphertext)),
    /Unable to decrypt|Invalid encrypted payload/u,
  );
  await assert.rejects(
    decryptEcho(encrypted.id, encrypted.key, mutateBase64Url(encrypted.iv), encrypted.ciphertext),
    /Unable to decrypt|Invalid encrypted payload/u,
  );
  await assert.rejects(
    decryptEcho(other.id, encrypted.key, encrypted.iv, encrypted.ciphertext),
    /Unable to decrypt/u,
  );
  await assert.rejects(
    decryptEcho(encrypted.id, mutateBase64Url(encrypted.key), encrypted.iv, encrypted.ciphertext),
    /Unable to decrypt/u,
  );
});

test('encodedPayloadByteLength matches encryptEcho payload limit', async () => {
  const limit = maxPlaintextBytes();
  // Quotes and newlines expand when serialized inside the JSON envelope.
  const emptyEnvelopeOverhead = encodedPayloadByteLength('');
  const escapingSample = '"\\\n'.repeat(100);
  const expectedEscapedLength = new TextEncoder().encode(
    JSON.stringify({ v: 1, message: escapingSample }),
  ).byteLength;
  assert.equal(encodedPayloadByteLength(escapingSample), expectedEscapedLength);
  assert.ok(encodedPayloadByteLength(escapingSample) > new TextEncoder().encode(escapingSample).byteLength);

  const exactFit = 'a'.repeat(limit - emptyEnvelopeOverhead);
  assert.equal(encodedPayloadByteLength(exactFit), limit);
  const encrypted = await encryptEcho(exactFit);
  assert.equal(await decryptEcho(encrypted.id, encrypted.key, encrypted.iv, encrypted.ciphertext), exactFit);

  const oneByteOver = `${exactFit}a`;
  assert.equal(encodedPayloadByteLength(oneByteOver), limit + 1);
  await assert.rejects(encryptEcho(oneByteOver), /too large/u);
});

test('base64url decoder rejects invalid lengths and non-canonical trailing bits', () => {
  assert.throws(() => base64UrlToBytes('A'), /Invalid base64url/u);
  assert.throws(() => base64UrlToBytes('AAAAA'), /Invalid base64url/u);

  // 32 zero bytes encode to 43 'A' chars; changing the last char to 'B' only sets unused trailing bits.
  const canonicalZeroKey = 'A'.repeat(43);
  const nonCanonicalKey = `${'A'.repeat(42)}B`;
  assert.equal(base64UrlToBytes(canonicalZeroKey).byteLength, 32);
  assert.throws(() => base64UrlToBytes(nonCanonicalKey), /Invalid base64url/u);

  const validId = 'A'.repeat(22);
  assert.equal(parseShareFragment(`#/open/${validId}.${nonCanonicalKey}`), null);
  assert.deepEqual(
    parseShareFragment(`#/open/${validId}.${canonicalZeroKey}`),
    { id: validId, key: canonicalZeroKey },
  );
});

// Produced by the 1.1.2 client. Links that are already in circulation must keep working.
test('links created by release 1.1.2 still decrypt', async () => {
  const secrets = parseShareFragment(
    '#/open/M7dMfQiNOhYe9zeRwZYJeA.lZgXqkJARd-XD34do9oMy_o6eTJ4SDzxH6aQbpKCvE0',
  );
  assert.ok(secrets);
  const accessToken = await deriveAccessToken(secrets.id, secrets.key);
  assert.equal(accessToken, 'NfLyNtMa0e66ZZptvnmf5nz-R0xZ7Otly0hklxvC2nw');
  const digest = await crypto.subtle.digest('SHA-256', base64UrlToBytes(accessToken));
  assert.equal(
    Buffer.from(digest).toString('base64url'),
    'j3hoeL6GoA3s209hLgO8CNqPqdbgvc0EWNHW2fMcXiE',
  );
  assert.equal(
    await decryptEcho(
      secrets.id,
      secrets.key,
      'sP9RzPayfIg-1TiT',
      '79FY85TsVN6DLWb5mkVK5ix0826kjtTtwtx7Wu2IVi9MofrnsNwxb7TyBBqAVcr6tuFVYapHjL0T1xc',
    ),
    'Legacy echo 👋 — ñ',
  );
});
