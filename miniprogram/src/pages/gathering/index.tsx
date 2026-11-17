import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter, useShareAppMessage } from '@tarojs/taro'
import { Button, Text, View } from '@tarojs/components'
import type { Gathering, MenuItem, Participant } from '../../../../shared/contracts'
import { ApiError } from '../../api/client'
import { createMenuItem, getGathering, joinByInviteCode, listMenuItems, updateMenuItem, type MenuDraft } from '../../api/gatherings'
import { DishEditor } from '../../components/DishEditor'
import { Notice } from '../../components/Notice'
import { getParticipant, getToken, getUser, saveParticipant } from '../../stores/session'
import { goTo, loginUrl } from '../../utils/navigation'

export default function GatheringPage() {
  const { params } = useRouter()
  const code = params.inviteCode || ''
  const [gathering, setGathering] = useState<Gathering | null>(null)
  const [participant, setParticipant] = useState<Participant | null>(() => getParticipant(code))
  const [items, setItems] = useState<MenuItem[]>([])
  const [editing, setEditing] = useState<MenuItem | null | undefined>(undefined)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const refresh = useCallback(async () => {
    if (!code) { setError('缺少邀请码'); return }
    if (!getToken()) { await goTo(loginUrl(code)); return }
    try {
      const joined = await joinByInviteCode(code)
      saveParticipant(code, joined.participant || null)
      setParticipant(joined.participant || null)
      const detail = await getGathering(code)
      setGathering(detail.gathering)
      setItems((await listMenuItems(detail.gathering.id)).menu_items)
      setError('')
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) await goTo(loginUrl(code))
      else setError('聚餐加载失败，请检查邀请码或下拉重试')
    }
  }, [code])
  useDidShow(() => { void refresh(); Taro.showShareMenu({ withShareTicket: false }) })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  useShareAppMessage(() => ({ title: gathering?.title || '一起点菜', path: `/pages/join/index?inviteCode=${encodeURIComponent(code)}` }))

  async function save(draft: MenuDraft) {
    if (!gathering || !participant || editing === undefined) return
    setBusy(true); setError('')
    try {
      if (editing) await updateMenuItem(editing, participant.id, draft)
      else await createMenuItem(gathering.id, participant.id, draft)
      setEditing(undefined)
      await refresh()
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) {
        setEditing(undefined)
        await refresh()
        setError('这道菜已被别人修改，请查看最新版本后再编辑')
      } else if (e instanceof ApiError && e.status === 403) {
        setEditing(undefined)
        await refresh()
        setError('菜单已锁定，无法继续修改')
      } else setError('保存失败，请稍后重试')
    } finally { setBusy(false) }
  }

  const editable = !!gathering && gathering.status === 'active' && !gathering.is_locked && new Date(gathering.expires_at).getTime() > Date.now()
  return <View className='page'>
    <Text className='title'>{gathering?.title || '聚餐'}</Text>
    {gathering && <Text className='muted'>{editable ? '菜单编辑中' : '菜单已锁定'} · {items.length} 道菜</Text>}
    {error && <Notice message={error} />}
    {gathering && <View className='actions'>
      <Button size='mini' onClick={() => void goTo(`/packages/review/index?inviteCode=${encodeURIComponent(code)}`)}>评分与照片</Button>
      {(participant?.role === 'host' || getUser()?.role === 'admin') && <Button size='mini' onClick={() => void goTo(`/packages/admin/index?inviteCode=${encodeURIComponent(code)}`)}>聚餐管理</Button>}
    </View>}
    {editable && participant && editing === undefined && <Button className='button' onClick={() => setEditing(null)}>添加菜品</Button>}
    {editing !== undefined && <DishEditor item={editing} defaultOwner={getUser()?.display_name || ''} busy={busy} onCancel={() => setEditing(undefined)} onSave={draft => void save(draft)} />}
    {items.map(item => <View className='card' key={item.id}>
      <Text className='dish-name'>{item.name}</Text>
      <Text className='muted'>{item.quantity} {item.unit || '份'} · {item.owner_name || '待认领'} · {item.status}</Text>
      {item.note && <Text className='muted'>{item.note}</Text>}
      {editable && participant && <Button size='mini' onClick={() => setEditing(item)}>编辑</Button>}
    </View>)}
    <Button onClick={() => void refresh()}>刷新菜单</Button>
  </View>
}
