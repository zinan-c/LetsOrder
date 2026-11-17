import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter } from '@tarojs/taro'
import { Button, Picker, Text, View } from '@tarojs/components'
import type { ActivityLog, Gathering, Participant } from '../../../../shared/contracts'
import { archiveGathering, getGathering, listActivityLogs, listParticipants, lockGathering, updateGatheringDeadline } from '../../api/gatherings'
import { Notice } from '../../components/Notice'
import { getParticipant, getUser } from '../../stores/session'
import { localDate } from '../../utils/datetime'

export default function AdminPage() {
  const { params } = useRouter()
  const code = params.inviteCode || ''
  const [gathering, setGathering] = useState<Gathering | null>(null)
  const [participants, setParticipants] = useState<Participant[]>([])
  const [logs, setLogs] = useState<ActivityLog[]>([])
  const [date, setDate] = useState('')
  const [time, setTime] = useState('18:00')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const authorized = getUser()?.role === 'admin' || getParticipant(code)?.role === 'host'
  const refresh = useCallback(async () => {
    if (!authorized || !code) { setError('没有管理权限'); return }
    try {
      const { gathering: current } = await getGathering(code)
      setGathering(current)
      setDate(localDate(new Date(current.expires_at)))
      setTime(new Date(current.expires_at).toTimeString().slice(0, 5))
      const [people, activity] = await Promise.all([listParticipants(current.id), listActivityLogs(current.id)])
      setParticipants(people.participants); setLogs(activity.activity_logs); setError('')
    } catch { setError('管理信息加载失败，请下拉重试') }
  }, [authorized, code])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  async function changeDeadline() {
    if (!gathering) return
    const value = new Date(`${date}T${time}:00`)
    if (!Number.isFinite(value.getTime())) { setError('截止时间无效'); return }
    setBusy(true)
    try { await updateGatheringDeadline(gathering.id, value.toISOString()); await refresh() }
    catch { setError('更新截止时间失败') }
    finally { setBusy(false) }
  }
  async function mutate(action: 'lock' | 'archive') {
    if (!gathering) return
    const confirmation = await Taro.showModal({ title: action === 'lock' ? '锁定菜单？' : '归档聚餐？', content: '此操作会影响所有参与者' })
    if (!confirmation.confirm) return
    setBusy(true)
    try {
      if (action === 'lock') { await lockGathering(gathering.id); await refresh() }
      else { await archiveGathering(gathering.id); await Taro.reLaunch({ url: '/pages/index/index' }) }
    } catch { setError(action === 'lock' ? '锁定失败' : '归档失败') }
    finally { setBusy(false) }
  }
  return <View className='page'><Text className='title'>聚餐管理</Text>
    {error && <Notice message={error} />}
    {gathering && authorized && <View className='card'>
      <Text className='title'>{gathering.title}</Text>
      <Text className='muted'>邀请码：{gathering.invite_code}</Text>
      <Text className='muted'>菜单截止时间</Text>
      <Picker mode='date' value={date} onChange={e => setDate(e.detail.value)}><View className='field'>日期：{date}</View></Picker>
      <Picker mode='time' value={time} onChange={e => setTime(e.detail.value)}><View className='field'>时间：{time}</View></Picker>
      <Button disabled={busy || gathering.status === 'archived'} onClick={() => void changeDeadline()}>更新截止时间</Button>
      {gathering.status === 'active' && <Button disabled={busy} onClick={() => void mutate('lock')}>立即锁定菜单</Button>}
      <Button disabled={busy || gathering.status === 'archived'} onClick={() => void mutate('archive')}>归档聚餐</Button>
    </View>}
    {authorized && <View className='card'><Text className='title'>参与者</Text>
      {participants.map(person => <Text className='muted' key={person.id}>{person.display_name} · {person.role}</Text>)}
    </View>}
    {authorized && <View className='card'><Text className='title'>活动记录</Text>
      {logs.map(log => <Text className='muted' key={log.id}>{log.actor_name || '系统'} · {log.action}</Text>)}
    </View>}
  </View>
}
