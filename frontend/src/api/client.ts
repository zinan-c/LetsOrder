import { clearAuthSession, getAuthToken } from '../utils/user';

const API_BASE_URL = import.meta.env.VITE_API_BASE_URL ?? '';

export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
    public body: unknown,
  ) {
    super(message);
    this.name = 'ApiError';
  }
}

async function responseError(response: Response) {
  const body = await response.json().catch(() => null);
  if (response.status === 401) {
    clearAuthSession();
  }

  return new ApiError(`API request failed: ${response.status}`, response.status, body);
}

function resolveProtectedApiUrl(path: string) {
  const apiBase = new URL(API_BASE_URL || window.location.origin, window.location.origin);
  const resolvedUrl = new URL(path, apiBase);
  if (resolvedUrl.origin !== apiBase.origin) {
    throw new Error('Protected resources must use the configured API origin.');
  }

  return resolvedUrl.toString();
}

export async function apiRequest<T>(
  path: string,
  options: RequestInit = {},
): Promise<T> {
  const { headers, ...requestOptions } = options;
  const authToken = getAuthToken();
  const isFormData = options.body instanceof FormData;
  const response = await fetch(`${API_BASE_URL}${path}`, {
    ...requestOptions,
    headers: {
      ...(isFormData ? {} : { 'Content-Type': 'application/json' }),
      ...(authToken ? { Authorization: `Bearer ${authToken}` } : {}),
      ...headers,
    },
  });

  if (!response.ok) {
    throw await responseError(response);
  }

  if (response.status === 204) {
    return undefined as T;
  }

  return response.json() as Promise<T>;
}

export async function fetchProtectedBlob(path: string) {
  const authToken = getAuthToken();
  const response = await fetch(resolveProtectedApiUrl(path), {
    headers: authToken ? { Authorization: `Bearer ${authToken}` } : {},
  });

  if (!response.ok) {
    throw await responseError(response);
  }

  return response.blob();
}
