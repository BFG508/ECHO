export interface CreateEchoRequest {
  id: string;
  ciphertext: string;
  iv: string;
  accessTokenHash: string;
  burnAfterReading: boolean;
  expiresInSeconds: number;
  /** Sent only for echoes with a passphrase. */
  maxFailedReveals?: number;
}

export interface CreateEchoResponse {
  id: string;
  createdAt: number;
  expiresAt: number;
}

export interface RevealEchoResponse {
  ciphertext: string;
  iv: string;
  burnAfterReading: boolean;
  createdAt: number;
  expiresAt: number;
}

export interface EncryptedEcho {
  secrets: ShareSecrets;
  accessToken: string;
  accessTokenHash: string;
  ciphertext: string;
  iv: string;
}

/** What the link carries after the # sign. */
export interface ShareSecrets {
  id: string;
  key: string;
  /** 1 for links made up to release 2.0.0, 2 since. */
  version: 1 | 2;
  /** Whether the echo also needs a passphrase sent another way. */
  passphrase: boolean;
}

export interface EchoKeys {
  secrets: ShareSecrets;
  aesKey: CryptoKey;
  aad: Uint8Array;
  accessProof: Uint8Array;
}
