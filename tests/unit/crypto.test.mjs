import test from 'node:test';
import assert from 'node:assert/strict';
import { base64UrlToBytes } from '../../app/dist/assets/crypto/base64.js';
import {
  accessTokenFor,
  decryptEcho,
  deriveEchoKeys,
  encodedPayloadByteLength,
  encryptEcho,
  formatShareFragment,
  maxPlaintextBytes,
  normalizePassphrase,
  paddedLength,
  parseShareFragment,
} from '../../app/dist/assets/crypto/echoCrypto.js';
import { argon2id } from '../../app/dist/assets/vendor/noble-hashes/argon2.js';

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

/** Encrypts and decrypts the way the sender and the recipient do. */
async function open(encrypted, passphrase, secrets = encrypted.secrets) {
  const keys = await deriveEchoKeys(secrets, passphrase);
  return decryptEcho(keys, encrypted.iv, encrypted.ciphertext);
}

const ciphertextBytes = (encrypted) => base64UrlToBytes(encrypted.ciphertext).byteLength;

test('encrypt/decrypt round trip preserves Unicode', async () => {
  const encrypted = await encryptEcho('Hello, ECHO 👋 — confidential');
  assert.equal(await open(encrypted), 'Hello, ECHO 👋 — confidential');
  assert.equal(encrypted.secrets.id.length, 22);
  assert.equal(encrypted.secrets.key.length, 43);
  assert.deepEqual([encrypted.secrets.version, encrypted.secrets.passphrase], [2, false]);
  assert.equal(encrypted.accessToken.length, 43);
  assert.equal(encrypted.accessTokenHash.length, 43);
  assert.equal(accessTokenFor(await deriveEchoKeys(encrypted.secrets)), encrypted.accessToken);
});

test('wrong AES key fails authentication', async () => {
  const first = await encryptEcho('secret');
  const second = await encryptEcho('different key');
  const mixed = { ...first.secrets, key: second.secrets.key };
  assert.notEqual(accessTokenFor(await deriveEchoKeys(mixed)), first.accessToken);
  await assert.rejects(open(first, undefined, mixed), /Unable to decrypt/u);
});

test('AAD binds ciphertext to its echo id', async () => {
  const first = await encryptEcho('secret');
  const other = await encryptEcho('other');
  await assert.rejects(
    open(first, undefined, { ...first.secrets, id: other.secrets.id }),
    /Unable to decrypt/u,
  );
});

test('share fragments round trip for every format and malformed ones are rejected', async () => {
  const plain = await encryptEcho('share me');
  const locked = await encryptEcho('share me too', 'a long passphrase');
  for (const secrets of [plain.secrets, locked.secrets, { ...plain.secrets, version: 1 }]) {
    const fragment = formatShareFragment(secrets);
    assert.deepEqual(parseShareFragment(fragment), secrets);
    assert.equal(parseShareFragment(`${fragment}x`), null);
  }
  assert.match(formatShareFragment(plain.secrets), /\.2$/u);
  assert.match(formatShareFragment(locked.secrets), /\.2p$/u);
  assert.equal(parseShareFragment('#/open/not-valid'), null);
  assert.equal(parseShareFragment(`${formatShareFragment(plain.secrets).slice(0, -2)}.3`), null);
});

test('randomized round trips preserve 200 varied messages', async () => {
  for (let index = 0; index < 200; index += 1) {
    const message = randomMessage(index);
    assert.equal(await open(await encryptEcho(message)), message);
  }
});

test('tampering with ciphertext, IV, id, key or format is rejected', async () => {
  const encrypted = await encryptEcho('tamper resistant');
  const other = await encryptEcho('other');
  const { secrets } = encrypted;

  await assert.rejects(
    open({ ...encrypted, ciphertext: mutateBase64Url(encrypted.ciphertext) }),
    /Unable to decrypt|Invalid encrypted payload/u,
  );
  await assert.rejects(
    open({ ...encrypted, iv: mutateBase64Url(encrypted.iv) }),
    /Unable to decrypt|Invalid encrypted payload/u,
  );
  await assert.rejects(open(encrypted, undefined, { ...secrets, id: other.secrets.id }), /Unable to decrypt/u);
  await assert.rejects(open(encrypted, undefined, { ...secrets, key: mutateBase64Url(secrets.key) }), /Unable to decrypt/u);
  await assert.rejects(open(encrypted, undefined, { ...secrets, version: 1 }), /Unable to decrypt/u);
});

test('padding hides the length of a message within its power of two', async () => {
  assert.equal(paddedLength(1), 256);
  assert.equal(paddedLength(256), 256);
  assert.equal(paddedLength(257), 512);
  assert.equal(paddedLength(maxPlaintextBytes()), maxPlaintextBytes());

  const short = await encryptEcho('hi');
  const longer = await encryptEcho('x'.repeat(200));
  assert.equal(ciphertextBytes(short), 256 + 16);
  assert.equal(ciphertextBytes(longer), ciphertextBytes(short));
  assert.equal(ciphertextBytes(await encryptEcho('x'.repeat(300))), 512 + 16);
  assert.equal(await open(short), 'hi');
});

test('a passphrase is needed, and only the right one opens the echo', async () => {
  const encrypted = await encryptEcho('behind two locks', 'correct horse battery');
  assert.equal(encrypted.secrets.passphrase, true);
  assert.equal(await open(encrypted, 'correct horse battery'), 'behind two locks');

  const wrong = await deriveEchoKeys(encrypted.secrets, 'correct horse batterz');
  assert.notEqual(accessTokenFor(wrong), encrypted.accessToken, 'a wrong passphrase cannot ask for the ciphertext');
  await assert.rejects(decryptEcho(wrong, encrypted.iv, encrypted.ciphertext), /Unable to decrypt/u);
  await assert.rejects(deriveEchoKeys(encrypted.secrets), /needs its passphrase/u);

  // Removing the passphrase mark from the link changes every derived value.
  const stripped = await deriveEchoKeys({ ...encrypted.secrets, passphrase: false });
  assert.notEqual(accessTokenFor(stripped), encrypted.accessToken);
});

test('passphrases are compared in NFC form and must have 8 characters', async () => {
  const composed = 'caf\u00e9 au lait';
  const decomposed = 'cafe\u0301 au lait';
  const encrypted = await encryptEcho('normalized', composed);
  assert.equal(await open(encrypted, decomposed), 'normalized');
  assert.throws(() => normalizePassphrase('seven 7'), /at least 8/u);
  assert.equal(normalizePassphrase('👋👋👋👋👋👋👋👋'), '👋👋👋👋👋👋👋👋');
});

// RFC 9106, section 5.3. Checks the copy of the library that the browser receives.
test('the Argon2id shipped to the browser matches RFC 9106', () => {
  const tag = argon2id(new Uint8Array(32).fill(1), new Uint8Array(16).fill(2), {
    t: 3,
    m: 32,
    p: 4,
    dkLen: 32,
    key: new Uint8Array(8).fill(3),
    personalization: new Uint8Array(12).fill(4),
  });
  assert.equal(
    Buffer.from(tag).toString('hex'),
    '0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659',
  );
});

test('encodedPayloadByteLength matches encryptEcho payload limit', async () => {
  const limit = maxPlaintextBytes();
  // Quotes and newlines expand when serialized inside the JSON envelope.
  const emptyEnvelopeOverhead = encodedPayloadByteLength('');
  const escapingSample = '"\\\n'.repeat(100);
  const expectedEscapedLength = new TextEncoder().encode(
    JSON.stringify({ v: 2, message: escapingSample }),
  ).byteLength;
  assert.equal(encodedPayloadByteLength(escapingSample), expectedEscapedLength);
  assert.ok(encodedPayloadByteLength(escapingSample) > new TextEncoder().encode(escapingSample).byteLength);

  const exactFit = 'a'.repeat(limit - emptyEnvelopeOverhead);
  assert.equal(encodedPayloadByteLength(exactFit), limit);
  const encrypted = await encryptEcho(exactFit);
  assert.equal(await open(encrypted), exactFit);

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
    { id: validId, key: canonicalZeroKey, version: 1, passphrase: false },
  );
});

// Produced by the 1.1.2 client. Links that are already in circulation must keep working.
test('links created by release 1.1.2 still decrypt', async () => {
  const secrets = parseShareFragment(
    '#/open/M7dMfQiNOhYe9zeRwZYJeA.lZgXqkJARd-XD34do9oMy_o6eTJ4SDzxH6aQbpKCvE0',
  );
  assert.ok(secrets);
  assert.equal(secrets.version, 1);
  const keys = await deriveEchoKeys(secrets);
  const accessToken = accessTokenFor(keys);
  assert.equal(accessToken, 'NfLyNtMa0e66ZZptvnmf5nz-R0xZ7Otly0hklxvC2nw');
  const digest = await crypto.subtle.digest('SHA-256', base64UrlToBytes(accessToken));
  assert.equal(
    Buffer.from(digest).toString('base64url'),
    'j3hoeL6GoA3s209hLgO8CNqPqdbgvc0EWNHW2fMcXiE',
  );
  assert.equal(
    await decryptEcho(
      keys,
      'sP9RzPayfIg-1TiT',
      '79FY85TsVN6DLWb5mkVK5ix0826kjtTtwtx7Wu2IVi9MofrnsNwxb7TyBBqAVcr6tuFVYapHjL0T1xc',
    ),
    'Legacy echo 👋 — ñ',
  );
});

// Produced by the 2.1.0 client, with and without a passphrase. Later releases must open them.
test('links created by release 2.1.0 still decrypt', async () => {
  const samples = [
    {
      fragment: '#/open/ZcnCKGnNdspEuy89U-WjvQ._9wijA7FF8sclZY5sv_nnLEDCPQybL0Q82Ak-l3lLjA.2',
      token: 'edx6zRUGgEgg-b4VXNWX7opWznjdKmxH2FQXYtLAl1U',
      iv: 'urNq0PMVMLoQu048',
      ciphertext: '2EhuKvjbj2z4XEzcLxzAV-PcYt3l7mXNgGpkxYyJ2pSfCC98vzpgiIelrRJe-T9RUd8QaTu6DohzBK7C7mCCv5d6P1fKybdSjPeM6gVAtIOoAT1cK7ac-Tk4ROQBUXy-blNd9kOEmBmsrtHzEPYS3e2rWQEGvqkIUSXgvcE7DBIumYj4q7MwU2_cTqtuAW11g1655odRm-uVYY2fbctZbTLXKJhTtXM9A8W5ZsXhRqlYqdeNrHezpMM9NeAKyFS2ZlAsDWyQshu3YWJZ1rV5BIXNuu9KM74OSnk9U2iADZR5RWEOLSAykJLWJErsrV0CW-ICOWuLEQIll0sTRSS_rm4HhjThhEDLcewbol10ObU',
    },
    {
      fragment: '#/open/1Oh-GJ6Bm690eqXwCTxJxA.3Udp2_oE-VLPGGySf-GUZJqAiUbQwVfbcofAfMEUaJ8.2p',
      passphrase: 'fixture passphrase 🔐',
      token: 'gNmtMTt0OpykH_SqZvrGhcN_AWiVBx6Gu4HpF8PvlN0',
      iv: 'X38t7iraqv_TKgjc',
      ciphertext: 'YleP3mhDgTaIa4WcGzVrmR5mgFb8CoOhbEkuZsuhzyDlACMfKNFYgi4DHMJp3JdmblHUrru5HQbDRfMhEMRWd4A6VUuvZuaI1uHCUwKGr0QBmo6AXmSQXRFiAq2Yu4OoDUXeweqs9kZ_KMV9iZ1Ogth-_zW8NkGMrsICs1ZmJlPVeQFyNIv6aHQ5M4OIvoZkDO9q0henmQFRpEaLgTxvox3dX8t4uLQGUFbo__-rKrXv5OqFJiT20e1q2Ls38dL0eaWBy8ZohjNEmNf7Sb0wm1avMgpXSulb1fPL8fC6TCXT4Nqsc9DaDdXsS477U3D6ObIZG4d4tCVbq8yAEucSqSfDYrWApr7s_mIV8jcuQO4',
    },
  ];
  for (const sample of samples) {
    const secrets = parseShareFragment(sample.fragment);
    assert.ok(secrets);
    const keys = await deriveEchoKeys(secrets, sample.passphrase);
    assert.equal(accessTokenFor(keys), sample.token);
    assert.equal(await decryptEcho(keys, sample.iv, sample.ciphertext), 'Format 2 echo 👋 — ñ');
  }
});
