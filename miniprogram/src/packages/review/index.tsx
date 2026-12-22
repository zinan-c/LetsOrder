import { useCallback, useEffect, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter } from '@tarojs/taro'
import { Button, Image, Input, Text, View } from '@tarojs/components'
import type { Gathering, MenuItem, MenuItemRatingSummary, Photo, Participant } from '../../../../shared/contracts'
import { getGathering, joinByInviteCode, listMenuItems, listRatings, rateMenuItem } from '../../api/gatherings'
import { deletePhoto, listPhotos, loadPhotoFile, updatePhotoCaption, uploadPhoto } from '../../api/photos'
import { Notice } from '../../components/Notice'
import { PageShell } from '../../components/PageShell'
import { StatusPill } from '../../components/StatusPill'
import { getToken, getUser, saveParticipant } from '../../stores/session'
import { goTo, loginUrl, gatheringUrl } from '../../utils/navigation'

function PhotoCard({ photo, canManage, onChanged }: { photo: Photo; canManage: boolean; onChanged: () => void }) {
  const [path, setPath] = useState('')
  const [editing, setEditing] = useState(false)
  const [caption, setCaption] = useState(photo.caption || '')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  useEffect(() => { if (!editing) setCaption(photo.caption || '') }, [photo.caption, editing])
  useEffect(() => {
    let active = true
    void loadPhotoFile(photo).then(value => { if (active) setPath(value) }).catch(() => { if (active) setError('Could not load this photo.') })
    return () => { active = false }
  }, [photo.id])
  async function saveTitle() {
    setBusy(true); setError('')
    try { await updatePhotoCaption(photo.id, caption.trim()); setEditing(false); onChanged() }
    catch { setError('Could not update this photo title.') }
    finally { setBusy(false) }
  }
  async function remove() {
    const decision = await Taro.showModal({ title: 'Delete this photo?', content: 'This removes the photo from the gathering memory wall. This action cannot be undone.' })
    if (!decision.confirm) return
    setBusy(true); setError('')
    try { await deletePhoto(photo.id); onChanged() }
    catch { setError('Could not delete this photo.') }
    finally { setBusy(false) }
  }
  return <View className='photo-card'>
    {path && <Image className='review-photo' src={path} mode='aspectFit' onClick={() => void Taro.previewImage({ current: path, urls: [path] })} />}
    {!path && !error && <Text className='muted'>Loading photo...</Text>}
    {editing ? <View>
      <Input className='field' value={caption} onInput={e => setCaption(e.detail.value)} />
      <View className='action-row'><Button className='button small' disabled={busy} onClick={() => void saveTitle()}>Save</Button><Button className='button small ghost' disabled={busy} onClick={() => setEditing(false)}>Cancel</Button></View>
    </View> : <Text className='body-copy'>{photo.caption || 'Image'}</Text>}
    {canManage && !editing && <View className='action-row'><Button className='button small ghost' onClick={() => setEditing(true)}>Edit title</Button><Button className='button small danger' disabled={busy} onClick={() => void remove()}>Delete</Button></View>}
    {error && <Notice message={error} />}
  </View>
}

export default function ReviewPage() {
  const { params } = useRouter()
  const code = params.inviteCode || ''
  const [gathering, setGathering] = useState<Gathering | null>(null)
  const [participant, setParticipant] = useState<Participant | null>(null)
  const [items, setItems] = useState<MenuItem[]>([])
  const [ratings, setRatings] = useState<MenuItemRatingSummary[]>([])
  const [photos, setPhotos] = useState<Photo[]>([])
  const [caption, setCaption] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const isAdmin = getUser()?.role === 'admin'
  const refreshPhotos = useCallback(async (id: string) => {
    try { setPhotos((await listPhotos(id)).photos) }
    catch { setError('Could not refresh photos. Pull down to retry.') }
  }, [])
  const refresh = useCallback(async () => {
    if (!code) { setError('Missing invitation code.'); return }
    if (!getToken()) { await goTo(loginUrl(code)); return }
    try {
      const joined = await joinByInviteCode(code)
      setParticipant(joined.participant || null)
      saveParticipant(code, joined.participant || null)
      const current = (await getGathering(code)).gathering
      setGathering(current)
      if (current.status !== 'locked' && current.status !== 'archived') {
        setItems([]); setRatings([]); setPhotos([]); setError('The final menu becomes available after this gathering is locked.'); return
      }
      const [menu, scores, gallery] = await Promise.all([listMenuItems(current.id), listRatings(current.id), listPhotos(current.id)])
      setItems(menu.menu_items.filter(item => item.status !== 'cancelled')); setRatings(scores.ratings); setPhotos(gallery.photos); setError('')
    } catch { setError('Could not load the review. Pull down to retry.') }
  }, [code])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  async function rate(item: MenuItem, score: number) {
    setBusy(true); setError('')
    try { await rateMenuItem(item.id, score); if (gathering) setRatings((await listRatings(gathering.id)).ratings) }
    catch { setError('Could not save this rating.') }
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
      await refreshPhotos(gathering.id)
    } catch (cause) {
      if (!String(cause).includes('cancel')) setError(cause instanceof Error ? cause.message : 'Could not upload this photo.')
    } finally { setBusy(false) }
  }
  const reviewable = gathering?.status === 'locked' || gathering?.status === 'archived'
  return <PageShell eyebrow='Gathering archive' title={gathering ? `${gathering.title} review` : 'Review'} description='After the menu locks, this page keeps the final menu and photo memories together.'>
    <View className='action-row'>
      {gathering && <StatusPill status={gathering.status} />}
      <Button className='button small secondary' onClick={() => void goTo(gatheringUrl(code))}>Back to menu</Button>
    </View>
    {error && <Notice message={error} />}
    {reviewable && gathering && <View>
      <View className='section-card'>
        <Text className='card-kicker'>Final menu</Text><Text className='section-title'>What made it to the table</Text>
        {items.map(item => {
          const summary = ratings.find(value => value.menu_item_id === item.id)
          return <View className='dish-card' key={item.id}>
            <Text className='card-kicker'>{item.category || 'Other'}</Text>
            <Text className='dish-name'>{item.name}</Text>
            <Text className='muted'>{item.quantity} {item.unit || 'plates'} · Chef: {item.owner_name || 'Unassigned'}</Text>
            <View className='action-row'><StatusPill status={item.status} /><Text className='muted'>Rating: {summary?.average_rating?.toFixed(1) || 'No ratings yet'} · {summary?.rating_count || 0} ratings</Text></View>
            {gathering.status === 'locked' && participant && !isAdmin && <View className='rating-row'>{[1, 2, 3, 4, 5].map(score =>
              <Button className={`star-button${score <= (summary?.my_rating || 0) ? ' active' : ''}`} key={score} disabled={busy} onClick={() => void rate(item, score)}>★</Button>
            )}</View>}
            {gathering.status === 'archived' && <Text className='muted'>Archived ratings are read-only.</Text>}
            {isAdmin && gathering.status === 'locked' && <Text className='muted'>Participants can rate dishes.</Text>}
          </View>
        })}
        {items.length === 0 && <Text className='empty-note'>No final menu items yet.</Text>}
      </View>
      <View className='section-card'>
        <Text className='card-kicker'>Photo wall</Text><Text className='section-title'>Little memories, neatly kept</Text>
        {gathering.status === 'locked' && participant && !isAdmin && <View>
          <View className='field-group'><Text className='field-label'>Photo title</Text><Input className='field' value={caption} placeholder='Grandma’s soup moment' onInput={e => setCaption(e.detail.value)} /></View>
          <Button className='button' disabled={busy} onClick={() => void chooseAndUpload()}>{busy ? 'Uploading...' : 'Upload photos'}</Button>
        </View>}
        {gathering.status === 'locked' && isAdmin && <Text className='muted'>Photo uploads are available to participants. Administrators can manage existing photos below.</Text>}
        {photos.map(photo => <PhotoCard key={photo.id} photo={photo} canManage={isAdmin} onChanged={() => void refreshPhotos(gathering.id)} />)}
        {photos.length === 0 && <Text className='empty-note'>No photos yet.</Text>}
      </View>
      <Button className='button ghost' onClick={() => void refresh()}>Refresh review</Button>
    </View>}
  </PageShell>
}
