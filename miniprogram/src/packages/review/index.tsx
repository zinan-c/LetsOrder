import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter } from '@tarojs/taro'
import { Button, Image, Input, Text, View } from '@tarojs/components'
import type { Gathering, MenuItem, MenuItemRatingSummary, Photo, Participant } from '../../../../shared/contracts'
import { getGathering, joinByInviteCode, listMenuItems, listRatings, rateMenuItem } from '../../api/gatherings'
import { listPhotos, loadPhotoFile, uploadPhoto } from '../../api/photos'
import { Notice } from '../../components/Notice'
import { getToken, saveParticipant } from '../../stores/session'
import { goTo, loginUrl } from '../../utils/navigation'

export default function ReviewPage() {
  const { params } = useRouter()
  const code = params.inviteCode || ''
  const [gathering, setGathering] = useState<Gathering | null>(null)
  const [participant, setParticipant] = useState<Participant | null>(null)
  const [items, setItems] = useState<MenuItem[]>([])
  const [ratings, setRatings] = useState<MenuItemRatingSummary[]>([])
  const [photos, setPhotos] = useState<Photo[]>([])
  const [imagePaths, setImagePaths] = useState<Record<string, string>>({})
  const [caption, setCaption] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const refresh = useCallback(async () => {
    if (!code) { setError('缺少邀请码'); return }
    if (!getToken()) { await goTo(loginUrl(code)); return }
    try {
      const joined = await joinByInviteCode(code)
      setParticipant(joined.participant || null)
      saveParticipant(code, joined.participant || null)
      const current = (await getGathering(code)).gathering
      setGathering(current)
      if (current.status !== 'locked' && current.status !== 'archived') {
        setItems([]); setRatings([]); setPhotos([]); setError('菜单锁定后即可评分和查看照片'); return
      }
      const [menu, scores, gallery] = await Promise.all([listMenuItems(current.id), listRatings(current.id), listPhotos(current.id)])
      setItems(menu.menu_items); setRatings(scores.ratings); setPhotos(gallery.photos); setError('')
    } catch { setError('回顾加载失败，请下拉重试') }
  }, [code])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })

  async function rate(item: MenuItem, score: number) {
    setBusy(true); setError('')
    try {
      await rateMenuItem(item.id, score)
      if (gathering) setRatings((await listRatings(gathering.id)).ratings)
    } catch { setError('评分失败，请稍后重试') }
    finally { setBusy(false) }
  }
  async function chooseAndUpload() {
    if (!gathering) return
    setBusy(true); setError('')
    try {
      const selection = await Taro.chooseMedia({ count: 1, mediaType: ['image'], sourceType: ['album', 'camera'] })
      const file = selection.tempFiles[0]
      if (!file) return
      await uploadPhoto(gathering.id, file.tempFilePath, caption.trim())
      setCaption('')
      setPhotos((await listPhotos(gathering.id)).photos)
    } catch (e) {
      if (!String(e).includes('cancel')) setError(e instanceof Error ? e.message : '照片上传失败')
    } finally { setBusy(false) }
  }
  async function openPhoto(photo: Photo) {
    setBusy(true); setError('')
    try {
      const path = imagePaths[photo.id] || await loadPhotoFile(photo)
      setImagePaths(previous => ({ ...previous, [photo.id]: path }))
      await Taro.previewImage({ current: path, urls: [path] })
    } catch { setError('照片加载失败，请稍后重试') }
    finally { setBusy(false) }
  }

  const reviewable = gathering?.status === 'locked' || gathering?.status === 'archived'
  return <View className='page'>
    <Text className='title'>{gathering?.title || '聚餐回顾'}</Text>
    {error && <Notice message={error} />}
    {reviewable && <View>
      <Text className='title'>菜品评分</Text>
      {items.map(item => {
        const summary = ratings.find(value => value.menu_item_id === item.id)
        return <View className='card' key={item.id}>
          <Text className='dish-name'>{item.name}</Text>
          <Text className='muted'>{summary?.rating_count || 0} 人评分 · 平均 {summary?.average_rating?.toFixed(1) || '—'} 分</Text>
          {gathering?.status === 'locked' && participant && <View className='rating-row'>{[1, 2, 3, 4, 5].map(score =>
            <Button key={score} size='mini' disabled={busy} type={summary?.my_rating === score ? 'primary' : 'default'} onClick={() => void rate(item, score)}>{score}</Button>
          )}</View>}
        </View>
      })}
      <Text className='title'>聚餐照片</Text>
      {gathering?.status === 'locked' && participant && <View className='card'>
        <Input className='field' placeholder='照片说明（可选）' value={caption} onInput={e => setCaption(e.detail.value)} />
        <Button className='button' disabled={busy} onClick={() => void chooseAndUpload()}>选择并上传照片</Button>
      </View>}
      {photos.map(photo => <View className='card' key={photo.id}>
        {imagePaths[photo.id] && <Image className='review-photo' src={imagePaths[photo.id]} mode='aspectFit' onClick={() => void openPhoto(photo)} />}
        <Text className='muted'>{photo.caption || '聚餐照片'}</Text>
        <Button size='mini' disabled={busy} onClick={() => void openPhoto(photo)}>查看照片</Button>
      </View>)}
      <Button onClick={() => void refresh()}>刷新回顾</Button>
    </View>}
  </View>
}
