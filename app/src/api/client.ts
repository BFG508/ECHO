import type { CreateEchoRequest, CreateEchoResponse, RevealEchoResponse } from '../types/echo.js';

export class ApiError extends Error {
  public constructor(
    public readonly status: number,
    public readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = 'ApiError';
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function isCreateResponse(value: unknown): value is CreateEchoResponse {
  return isRecord(value)
    && typeof value.id === 'string'
    && typeof value.createdAt === 'number'
    && typeof value.expiresAt === 'number';
}

function isRevealResponse(value: unknown): value is RevealEchoResponse {
  return isRecord(value)
    && typeof value.ciphertext === 'string'
    && typeof value.iv === 'string'
    && typeof value.burnAfterReading === 'boolean'
    && typeof value.createdAt === 'number'
    && typeof value.expiresAt === 'number';
}

function errorFrom(status: number, payload: unknown): ApiError {
  const detail = isRecord(payload) ? payload.error : undefined;
  const code = isRecord(detail) ? detail.code : undefined;
  const message = isRecord(detail) ? detail.message : undefined;
  return new ApiError(
    status,
    typeof code === 'string' ? code : 'request_failed',
    typeof message === 'string' ? message : 'The request could not be completed.',
  );
}

async function postJson<T>(
  url: string,
  body: unknown,
  isExpected: (payload: unknown) => payload is T,
): Promise<T> {
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      cache: 'no-store',
      credentials: 'omit',
    });
  } catch {
    throw new ApiError(0, 'unreachable', 'ECHO could not reach the server. Check your connection and try again.');
  }

  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    throw new ApiError(response.status, 'invalid_response', 'The server returned an invalid response.');
  }

  if (!response.ok) {
    throw errorFrom(response.status, payload);
  }
  if (!isExpected(payload)) {
    throw new ApiError(response.status, 'invalid_response', 'The server returned an invalid response.');
  }
  return payload;
}

export async function createEcho(payload: CreateEchoRequest): Promise<CreateEchoResponse> {
  return postJson('/api/echoes', payload, isCreateResponse);
}

export async function revealEcho(id: string, accessToken: string): Promise<RevealEchoResponse> {
  return postJson(`/api/echoes/${encodeURIComponent(id)}/reveal`, { accessToken }, isRevealResponse);
}
