import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter, useShareAppMessage } from '@tarojs/taro'
import { Button, Picker, Text, View } from '@tarojs/components'
import type { ActivityLog, Gathering, Participant } from '../../../../shared/contracts'
import { archiveGathering, getGathering, listActivityLogs, listParticipants, lockGathering, updateGatheringDeadline } from '../../api/gatherings'
import { Notice } from '../../components/Notice'
import { PageShell } from '../../components/PageShell'
import { StatusPill } from '../../components/StatusPill'
import { getHostClaim, getParticipant, getUser } from '../../stores/session'
import { formatDateTime, localDate } from '../../utils/datetime'
import { gatheringUrl, goTo } from '../../utils/navigation'

export default function AdminPage() {
  const { params } = useRouter()
  const code = params.inviteCode || ''
  const [gathering, setGathering] = useState<Gathering | null>(null)
  const [participants, setParticipants] = useState<Participant[]>([])
  const [logs, setLogs] = useState<ActivityLog[]>([])
  const [showAllPeople, setShowAllPeople] = useState(false)
  const [showAllLogs, setShowAllLogs] = useState(false)
  const [date, setDate] = useState('')
  const [time, setTime] = useState('18:00')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [feedback, setFeedback] = useState('')
  const authorized = getUser()?.role === 'admin' || getParticipant(code)?.role === 'host'
  const claimCode = getUser()?.role === 'admin' ? getHostClaim(code) : ''
  const refresh = useCallback(async () => {
    if (!authorized || !code) { setError('You do not have host controls for this gathering.'); return }
    try {
      const { gathering: current } = await getGathering(code)
      setGathering(current)
      setDate(localDate(new Date(current.expires_at)))
      setTime(new Date(current.expires_at).toTimeString().slice(0, 5))
      const [people, activity] = await Promise.all([listParticipants(current.id), listActivityLogs(current.id)])
      setParticipants(people.participants); setLogs(activity.activity_logs); setError('')
    } catch { setError('Could not load host controls. Pull down to retry.') }
  }, [authorized, code])
  useDidShow(() => { void refresh(); Taro.showShareMenu({ withShareTicket: false }) })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  useShareAppMessage(() => ({ title: gathering?.title || 'LetsOrder', path: `/pages/join/index?inviteCode=${encodeURIComponent(code)}` }))
  async function copy(value: string) {
    try { await Taro.setClipboardData({ data: value }); setFeedback('Copied') }
    catch { setError('Could not copy. Please copy the code manually.') }
  }
  async function changeDeadline() {
    if (!gathering) return
    const value = new Date(`${date}T${time}:00`)
    if (!Number.isFinite(value.getTime())) { setError('Enter a valid deadline.'); return }
    setBusy(true); setError('')
    try { await updateGatheringDeadline(gathering.id, value.toISOString()); await refresh(); setFeedback('Updated') }
    catch { setError('Could not update the deadline.') }
    finally { setBusy(false) }
  }
  async function mutate(action: 'lock' | 'archive') {
    if (!gathering) return
    const confirmation = await Taro.showModal({ title: action === 'lock' ? 'Lock the menu?' : 'Archive gathering?', content: action === 'lock' ? 'Participants will no longer be able to edit dishes.' : 'This gathering will leave the active menus list.' })
    if (!confirmation.confirm) return
    setBusy(true); setError('')
    try {
      if (action === 'lock') { await lockGathering(gathering.id); await refresh(); setFeedback('Menu locked') }
      else { await archiveGathering(gathering.id); await Taro.reLaunch({ url: '/pages/index/index' }) }
    } catch { setError(action === 'lock' ? 'Could not lock this menu.' : 'Could not archive this gathering.') }
    finally { setBusy(false) }
  }
  return <PageShell eyebrow='Host controls' title='Gathering on track' description='Copy the invitation, adjust the editing window, and lock the menu when everyone has had their say.'>
    {error && <Notice message={error} />}
    {feedback && <Text className='success'>{feedback}</Text>}
    {gathering && authorized && <View>
      <View className='result-panel'>
        <Text className='section-title'>Invitation code</Text>
        <Text className='body-copy' userSelect>{gathering.invite_code}</Text>
        {claimCode && <View className='field-group'><Text className='field-label'>Host claim code</Text><Text className='body-copy' userSelect>{claimCode}</Text></View>}
        <View className='action-row'>
          <Button className='button small' onClick={() => void copy(gathering.invite_code)}>Copy invite</Button>
          <Button className='button small secondary' openType='share'>Share invitation</Button>
          <Button className='button small secondary' onClick={() => void goTo(gatheringUrl(code))}>Enter menu</Button>
          {claimCode && <Button className='button small ghost' onClick={() => void copy(claimCode)}>Copy host code</Button>}
        </View>
      </View>
      <View className='section-card'>
        <Text className='card-kicker'>Menu editing deadline</Text>
        <View className='toolbar'>
          <Picker mode='date' value={date} onChange={e => setDate(e.detail.value)}><View className='field picker-field'>{date}</View></Picker>
          <Picker mode='time' value={time} onChange={e => setTime(e.detail.value)}><View className='field picker-field'>{time}</View></Picker>
        </View>
        <Text className='muted'>Current deadline: {formatDateTime(gathering.expires_at)}</Text>
        <Button className='button' disabled={busy || gathering.status === 'archived'} onClick={() => void changeDeadline()}>{busy ? 'Updating...' : 'Update deadline'}</Button>
        <Button className='button danger' disabled={busy || gathering.status !== 'active' || gathering.is_locked} onClick={() => void mutate('lock')}>{gathering.status !== 'active' || gathering.is_locked ? 'Already locked' : 'Lock menu now'}</Button>
        <Button className='button danger' disabled={busy || gathering.status === 'archived'} onClick={() => void mutate('archive')}>Archive gathering</Button>
      </View>
      <View className='section-card'>
        <Text className='card-kicker'>Participants</Text><Text className='section-title'>{participants.length} joined</Text><StatusPill status={gathering.status} />
        {(showAllPeople ? participants : participants.slice(0, 4)).map(person => <Text className='body-copy' key={person.id}>{person.display_name} · {person.role}</Text>)}
        {participants.length > 4 && <Button className='button small ghost' onClick={() => setShowAllPeople(!showAllPeople)}>{showAllPeople ? 'Show less' : 'More...'}</Button>}
      </View>
      <View className='section-card'>
        <Text className='card-kicker'>Activity log</Text><Text className='section-title'>Recent changes</Text>
        {(showAllLogs ? logs : logs.slice(0, 4)).map(log => <Text className='body-copy' key={log.id}>{log.actor_name || 'System'} · {log.action.replace(/_/g, ' ')} · {formatDateTime(log.created_at)}</Text>)}
        {logs.length > 4 && <Button className='button small ghost' onClick={() => setShowAllLogs(!showAllLogs)}>{showAllLogs ? 'Show less' : 'More...'}</Button>}
      </View>
    </View>}
  </PageShell>
}
