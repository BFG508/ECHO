import { base64UrlToBytes, bytesToBase64Url } from './base64.js';
import type { EchoKeys, EncryptedEcho, ShareSecrets } from '../types/echo.js';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('utf-8', { fatal: true });
const MASTER_SECRET_BYTES = 32;
const ID_BYTES = 16;
const IV_BYTES = 12;
/** Format written by this client. Format 1 links, made up to release 2.0.0, still open. */
const FORMAT_VERSION = 2;
const MAX_PLAINTEXT_BYTES = 65_536;
/** The smallest padded size. Messages grow to the next power of two from here. */
const MIN_PADDED_BYTES = 256;
const MIN_PASSPHRASE_CHARACTERS = 8;
const MAX_PASSPHRASE_CHARACTERS = 1_024;
/**
 * Argon2id settings from RFC 9106, section 4, second recommendation: 64 MiB and three
 * passes. One lane, because browsers run this on one thread.
 */
const ARGON2 = { m: 65_536, t: 3, p: 1, dkLen: 32 } as const;
/** Wrong passphrases the server accepts before it deletes an echo. */
export const MAX_FAILED_REVEALS = 5;

const V1_ENCRYPTION_INFO = textEncoder.encode('ECHO:encryption:v1');
const V1_ACCESS_INFO = textEncoder.encode('ECHO:access:v1');
const ARGON2_SALT_PREFIX = textEncoder.encode('ECHO:passphrase:v2:');

function randomBytes(length: number): Uint8Array {
  const bytes = new Uint8Array(length);
  crypto.getRandomValues(bytes);
  return bytes;
}

function concat(...parts: Uint8Array[]): Uint8Array {
  const output = new Uint8Array(parts.reduce((total, part) => total + part.byteLength, 0));
  let offset = 0;
  for (const part of parts) {
    output.set(part, offset);
    offset += part.byteLength;
  }
  return output;
}

/** Labels that bind every key and the ciphertext to a format and a passphrase mode. */
function labels(secrets: ShareSecrets): { encryption: Uint8Array; access: Uint8Array; aad: Uint8Array } {
  if (secrets.version === 1) {
    return {
      encryption: V1_ENCRYPTION_INFO,
      access: V1_ACCESS_INFO,
      aad: textEncoder.encode(`ECHO:v1:${secrets.id}`),
    };
  }
  const mode = secrets.passphrase ? 'p' : 'n';
  return {
    encryption: textEncoder.encode(`ECHO:encryption:v2:${mode}`),
    access: textEncoder.encode(`ECHO:access:v2:${mode}`),
    aad: textEncoder.encode(`ECHO:v2:${mode}:${secrets.id}`),
  };
}

function idBytesFor(id: string): Uint8Array {
  const idBytes = base64UrlToBytes(id);
  if (idBytes.byteLength !== ID_BYTES) {
    throw new Error('Invalid echo identifier.');
  }
  return idBytes;
}

/** Checks a passphrase and returns its NFC form, so every keyboard spells it the same way. */
export function normalizePassphrase(passphrase: string): string {
  const normalized = passphrase.normalize('NFC');
  const characters = [...normalized].length;
  if (characters < MIN_PASSPHRASE_CHARACTERS) {
    throw new Error(`The passphrase needs at least ${MIN_PASSPHRASE_CHARACTERS} characters.`);
  }
  if (characters > MAX_PASSPHRASE_CHARACTERS) {
    throw new Error(`The passphrase can have at most ${MAX_PASSPHRASE_CHARACTERS.toLocaleString('en')} characters.`);
  }
  return normalized;
}

export function minPassphraseCharacters(): number {
  return MIN_PASSPHRASE_CHARACTERS;
}

/**
 * Derives the AES key and the access proof of an echo.
 *
 * Format 2 with a passphrase feeds the link secret and an Argon2id hash of the
 * passphrase into HKDF together, so neither one alone can open the echo or burn it.
 */
export async function deriveEchoKeys(secrets: ShareSecrets, passphrase?: string): Promise<EchoKeys> {
  const masterSecret = base64UrlToBytes(secrets.key);
  if (masterSecret.byteLength !== MASTER_SECRET_BYTES) {
    throw new Error('Invalid encryption secret.');
  }
  const idBytes = idBytesFor(secrets.id);

  let inputKey = masterSecret;
  if (secrets.version === 2 && secrets.passphrase) {
    if (passphrase === undefined) {
      throw new Error('This echo needs its passphrase.');
    }
    // Downloaded only for echoes with a passphrase, so other pages load less.
    const { argon2idAsync } = await import('../vendor/noble-hashes/argon2.js');
    const stretched = await argon2idAsync(
      textEncoder.encode(normalizePassphrase(passphrase)),
      concat(ARGON2_SALT_PREFIX, idBytes),
      ARGON2,
    );
    inputKey = concat(masterSecret, stretched);
    stretched.fill(0);
  }

  const hkdf = await crypto.subtle.importKey('raw', inputKey, 'HKDF', false, ['deriveKey', 'deriveBits']);
  if (inputKey !== masterSecret) inputKey.fill(0);
  masterSecret.fill(0);

  const { encryption, access, aad } = labels(secrets);
  const aesKey = await crypto.subtle.deriveKey(
    { name: 'HKDF', hash: 'SHA-256', salt: idBytes, info: encryption },
    hkdf,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt'],
  );
  const proof = new Uint8Array(await crypto.subtle.deriveBits(
    { name: 'HKDF', hash: 'SHA-256', salt: idBytes, info: access },
    hkdf,
    256,
  ));
  return { secrets, aesKey, aad, accessProof: proof };
}

async function sha256(bytes: Uint8Array): Promise<Uint8Array> {
  const digest = await crypto.subtle.digest('SHA-256', bytes);
  return new Uint8Array(digest);
}

function envelope(message: string): Uint8Array {
  return textEncoder.encode(JSON.stringify({ v: FORMAT_VERSION, message }));
}

/**
 * Size after padding: the next power of two, at least 256 bytes. The server and the
 * network learn only that bucket, never the exact length.
 */
export function paddedLength(length: number): number {
  let size = MIN_PADDED_BYTES;
  while (size < length) size *= 2;
  return size;
}

export function plaintextByteLength(message: string): number {
  return textEncoder.encode(message).byteLength;
}

export function encodedPayloadByteLength(message: string): number {
  return envelope(message).byteLength;
}

export function maxPlaintextBytes(): number {
  return MAX_PLAINTEXT_BYTES;
}

export async function encryptEcho(message: string, passphrase?: string): Promise<EncryptedEcho> {
  if (message.trim().length === 0) {
    throw new Error('Message cannot be empty.');
  }

  const encoded = envelope(message);
  if (encoded.byteLength > MAX_PLAINTEXT_BYTES) {
    throw new Error('Message is too large.');
  }
  // Zero bytes cannot end a JSON text, so the reader strips them unambiguously.
  const plaintext = new Uint8Array(paddedLength(encoded.byteLength));
  plaintext.set(encoded);
  encoded.fill(0);

  const secrets: ShareSecrets = {
    id: bytesToBase64Url(randomBytes(ID_BYTES)),
    key: bytesToBase64Url(randomBytes(MASTER_SECRET_BYTES)),
    version: FORMAT_VERSION,
    passphrase: passphrase !== undefined,
  };
  const keys = await deriveEchoKeys(secrets, passphrase);
  const iv = randomBytes(IV_BYTES);
  const ciphertext = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: keys.aad, tagLength: 128 },
    keys.aesKey,
    plaintext,
  );
  plaintext.fill(0);

  return {
    secrets,
    accessToken: bytesToBase64Url(keys.accessProof),
    accessTokenHash: bytesToBase64Url(await sha256(keys.accessProof)),
    ciphertext: bytesToBase64Url(new Uint8Array(ciphertext)),
    iv: bytesToBase64Url(iv),
  };
}

export function accessTokenFor(keys: EchoKeys): string {
  return bytesToBase64Url(keys.accessProof);
}

function unpad(plaintext: Uint8Array): Uint8Array {
  let end = plaintext.byteLength;
  while (end > 0 && plaintext[end - 1] === 0) end -= 1;
  return plaintext.subarray(0, end);
}

export async function decryptEcho(keys: EchoKeys, encodedIv: string, encodedCiphertext: string): Promise<string> {
  const iv = base64UrlToBytes(encodedIv);
  const ciphertext = base64UrlToBytes(encodedCiphertext);
  if (iv.byteLength !== IV_BYTES) {
    throw new Error('Invalid encrypted payload.');
  }

  let plaintext: Uint8Array;
  try {
    plaintext = new Uint8Array(await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv, additionalData: keys.aad, tagLength: 128 },
      keys.aesKey,
      ciphertext,
    ));
  } catch {
    throw new Error('Unable to decrypt this echo. The link may be invalid or altered.');
  }

  try {
    const decoded: unknown = JSON.parse(textDecoder.decode(
      keys.secrets.version === 1 ? plaintext : unpad(plaintext),
    ));
    plaintext.fill(0);
    if (
      typeof decoded !== 'object'
      || decoded === null
      || !('v' in decoded)
      || !('message' in decoded)
      || decoded.v !== keys.secrets.version
      || typeof decoded.message !== 'string'
    ) {
      throw new Error('Invalid encrypted payload.');
    }
    return decoded.message;
  } catch {
    plaintext.fill(0);
    throw new Error('Invalid encrypted payload.');
  }
}

export function formatShareFragment(secrets: ShareSecrets): string {
  const base = `#/open/${secrets.id}.${secrets.key}`;
  if (secrets.version === 1) return base;
  return `${base}.2${secrets.passphrase ? 'p' : ''}`;
}

export function parseShareFragment(hash: string): ShareSecrets | null {
  const match = /^#\/open\/([A-Za-z0-9_-]{22})\.([A-Za-z0-9_-]{43})(?:\.(2p?))?$/u.exec(hash);
  if (match === null) {
    return null;
  }

  const [, id, key, format] = match;
  if (id === undefined || key === undefined) {
    return null;
  }

  try {
    if (base64UrlToBytes(id).byteLength !== ID_BYTES) return null;
    if (base64UrlToBytes(key).byteLength !== MASTER_SECRET_BYTES) return null;
  } catch {
    return null;
  }

  return format === undefined
    ? { id, key, version: 1, passphrase: false }
    : { id, key, version: 2, passphrase: format === '2p' };
}
