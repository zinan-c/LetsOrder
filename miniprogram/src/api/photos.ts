import Taro from '@tarojs/taro'
import type { Photo } from '../../../shared/contracts'
import { apiBinaryRequest, apiRequest } from './client'
import { listPhotos as fetchPhotos } from './gatherings'

export const listPhotos = fetchPhotos

export const updatePhotoCaption = (photoId: string, caption: string) =>
  apiRequest<{ photo: Photo }>(`/api/photos/${encodeURIComponent(photoId)}`, 'PATCH', { caption })

export const deletePhoto = (photoId: string) =>
  apiRequest<{ photo: Photo }>(`/api/photos/${encodeURIComponent(photoId)}`, 'DELETE')

function utf8(value: string): Uint8Array {
  const encoded = encodeURIComponent(value)
  const bytes: number[] = []
  for (let i = 0; i < encoded.length; i += 1) {
    if (encoded[i] === '%') { bytes.push(parseInt(encoded.slice(i + 1, i + 3), 16)); i += 2 }
    else bytes.push(encoded.charCodeAt(i))
  }
  return new Uint8Array(bytes)
}

function concat(...parts: Uint8Array[]): ArrayBuffer {
  const result = new Uint8Array(parts.reduce((size, part) => size + part.length, 0))
  let offset = 0
  for (const part of parts) { result.set(part, offset); offset += part.length }
  return result.buffer
}

function imageExtension(bytes: Uint8Array): 'jpg' | 'png' | 'webp' | 'gif' | null {
  if (bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return 'jpg'
  if (bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47) return 'png'
  if (String.fromCharCode(...bytes.slice(0, 4)) === 'RIFF' && String.fromCharCode(...bytes.slice(8, 12)) === 'WEBP') return 'webp'
  if (String.fromCharCode(...bytes.slice(0, 3)) === 'GIF') return 'gif'
  return null
}

export async function uploadPhoto(gatheringId: string, filePath: string, caption: string): Promise<void> {
  const file = Taro.getFileSystemManager().readFileSync(filePath) as ArrayBuffer
  const bytes = new Uint8Array(file)
  if (bytes.byteLength > 8 * 1024 * 1024) throw new Error('Photos cannot exceed 8 MB.')
  const extension = imageExtension(bytes)
  if (!extension) throw new Error('Use a JPG, PNG, WebP, or GIF photo.')
  const boundary = `letsorder-${Date.now()}`
  const mime = extension === 'jpg' ? 'image/jpeg' : `image/${extension}`
  const body = concat(
    utf8(`--${boundary}\r\nContent-Disposition: form-data; name="caption"\r\n\r\n${caption}\r\n`),
    utf8(`--${boundary}\r\nContent-Disposition: form-data; name="file"; filename="photo.${extension}"\r\nContent-Type: ${mime}\r\n\r\n`),
    bytes,
    utf8(`\r\n--${boundary}--\r\n`)
  )
  await apiBinaryRequest(`/api/gatherings/${encodeURIComponent(gatheringId)}/photos`, 'POST', body, `multipart/form-data; boundary=${boundary}`)
}

export async function loadPhotoFile(photo: Photo): Promise<string> {
  const bytes = await apiBinaryRequest(photo.file_url, 'GET')
  const ext = photo.file_url.split('.').pop() || 'jpg'
  const path = `${Taro.env.USER_DATA_PATH}/letsorder-${photo.id}.${ext}`
  Taro.getFileSystemManager().writeFileSync(path, bytes)
  return path
}
