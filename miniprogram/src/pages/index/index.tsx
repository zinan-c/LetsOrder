import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh } from '@tarojs/taro'
import { Button, Text, View } from '@tarojs/components'
import type { GatheringListItem } from '../../../../shared/contracts'
import { archiveGathering, listGatherings } from '../../api/gatherings'
import { getMe } from '../../api/auth'
import { getToken, getUser } from '../../stores/session'
import { gatheringUrl, goTo, joinUrl, loginUrl } from '../../utils/navigation'
import { formatDateTime } from '../../utils/datetime'
import { Notice } from '../../components/Notice'
import { PageShell } from '../../components/PageShell'
import { StatusPill } from '../../components/StatusPill'

export default function HomePage() {
  const [items, setItems] = useState<GatheringListItem[]>([])
  const [loading, setLoading] = useState(Boolean(getToken()))
  const [error, setError] = useState('')
  const [archivingId, setArchivingId] = useState('')
  const [user, setUser] = useState(getUser())
  const refresh = useCallback(async () => {
    if (!getToken()) { setUser(null); setItems([]); setLoading(false); return }
    setLoading(true)
    try {
      setUser((await getMe()).user)
      setItems((await listGatherings()).gatherings)
      setError('')
    } catch { setUser(getUser()); setError('Could not load menus. Pull down to retry.') }
    finally { setLoading(false) }
  }, [])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  async function archive(item: GatheringListItem) {
    const choice = await Taro.showModal({ title: `Delete ${item.title}?`, content: 'This removes the menu from the active list. The data is archived instead of permanently destroyed.' })
    if (!choice.confirm) return
    setArchivingId(item.id); setError('')
    try { await archiveGathering(item.id); await refresh() }
    catch { setError('Could not delete this menu. Please try again.') }
    finally { setArchivingId('') }
  }
  return <PageShell eyebrow='Menus' title='Choose one menu' description='Browse family gathering menus, then open one to edit dishes, claim prep work, and review what changed.' section='menus'>
    {!user && <View className='result-panel'><Text className='body-copy'>Log in before viewing or changing gathering menus.</Text><Button className='button' onClick={() => void goTo(loginUrl())}>Log in</Button></View>}
    {user && <View className='action-row'>
      <Button className='button secondary' onClick={() => void goTo(joinUrl())}>Join a gathering</Button>
      {user.role === 'admin' && <Button className='button' onClick={() => void goTo('/packages/admin/create')}>Create invitation</Button>}
    </View>}
    {error && <Notice message={error} />}
    {loading && <Text className='empty-note'>Loading menus...</Text>}
    {user && items.map(item => <View className='menu-row' key={item.id}>
      <View onClick={() => void goTo(gatheringUrl(item.invite_code))}>
        <Text className='menu-row-title'>{item.title}</Text>
        {item.description && <Text className='body-copy'>{item.description}</Text>}
        <View className='meta-row'><StatusPill status={item.status} /><Text className='muted'>{item.item_count} items</Text><Text className='muted'>{item.prepared_count} prepared</Text><Text className='muted'>{item.participant_count} people</Text></View>
        <Text className='muted'>Locks at {formatDateTime(item.expires_at)}</Text>
      </View>
      {user.role === 'admin' && <Button className='button small danger' disabled={!!archivingId} onClick={() => void archive(item)}>{archivingId === item.id ? 'Deleting...' : 'Delete'}</Button>}
    </View>)}
    {user && !loading && !error && items.length === 0 && <Text className='empty-note'>{user.role === 'admin' ? 'No gatherings yet.' : 'No menus joined yet.'}</Text>}
  </PageShell>
}
