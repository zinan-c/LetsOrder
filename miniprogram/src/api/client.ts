import { cloudConfig } from './config'
import { clearSession, getToken } from '../stores/session'

let initialized = false

export function initCloud() {
  if (initialized) return
  if (cloudConfig.env.startsWith('REPLACE_')) return
  wx.cloud.init({ env: cloudConfig.env, traceUser: true })
  initialized = true
}

export class ApiError extends Error {
  constructor(public status: number, public body: unknown) {
    super(`API request failed: ${status}`)
  }
}

export async function apiRequest<T>(path: string, method = 'GET', data?: unknown): Promise<T> {
  if (cloudConfig.env.startsWith('REPLACE_') || cloudConfig.service.startsWith('REPLACE_')) {
    throw new Error('Configure the CloudBase environment and service before making requests.')
  }
  initCloud()
  const token = getToken()
  const response = await wx.cloud.callContainer({
    config: { env: cloudConfig.env },
    path,
    method,
    header: {
      'X-WX-SERVICE': cloudConfig.service,
      'Content-Type': 'application/json',
      ...(token ? { Authorization: `Bearer ${token}` } : {})
    },
    ...(data === undefined ? {} : { data })
  })
  if (response.statusCode === 401) clearSession()
  if (response.statusCode < 200 || response.statusCode >= 300) {
    throw new ApiError(response.statusCode, response.data)
  }
  return response.data as T
}

export async function apiBinaryRequest(path: string, method: 'GET' | 'POST', data?: ArrayBuffer, contentType?: string): Promise<ArrayBuffer> {
  if (cloudConfig.env.startsWith('REPLACE_') || cloudConfig.service.startsWith('REPLACE_')) {
    throw new Error('Configure the CloudBase environment and service before making requests.')
  }
  initCloud()
  const token = getToken()
  const response = await wx.cloud.callContainer({
    config: { env: cloudConfig.env }, path, method,
    responseType: 'arraybuffer', dataType: 'text',
    header: {
      'X-WX-SERVICE': cloudConfig.service,
      ...(contentType ? { 'Content-Type': contentType } : {}),
      ...(token ? { Authorization: `Bearer ${token}` } : {})
    },
    ...(data ? { data } : {})
  })
  if (response.statusCode === 401) clearSession()
  if (response.statusCode < 200 || response.statusCode >= 300) throw new ApiError(response.statusCode, response.data)
  return response.data as ArrayBuffer
}
