import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter } from '@tarojs/taro'
import { Button, Input, Text, View } from '@tarojs/components'
import type { GatheringListItem } from '../../../../shared/contracts'
import { claimHost, joinByInviteCode, listActiveGatherings } from '../../api/gatherings'
import { getToken, saveParticipant } from '../../stores/session'
import { gatheringUrl, goTo, loginUrl } from '../../utils/navigation'
import { formatDateTime } from '../../utils/datetime'
import { Notice } from '../../components/Notice'
import { PageShell } from '../../components/PageShell'
import { StatusPill } from '../../components/StatusPill'

export default function JoinPage() {
  const { params } = useRouter()
  const [code, setCode] = useState(params.inviteCode || '')
  const [claimToken, setClaimToken] = useState('')
  const [active, setActive] = useState<GatheringListItem[]>([])
  const [loading, setLoading] = useState(Boolean(getToken()))
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const refresh = useCallback(async () => {
    if (!getToken()) return
    setLoading(true)
    try { setActive((await listActiveGatherings()).gatherings); setError('') }
    catch { setError('Could not load active gatherings. Pull down to retry.') }
    finally { setLoading(false) }
  }, [])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  async function join(inviteCode: string, useClaimCode = false) {
    if (!inviteCode.trim() || busy) return
    if (!getToken()) { await goTo(loginUrl(inviteCode)); return }
    setBusy(true); setError('')
    try {
      const joined = await joinByInviteCode(inviteCode.trim())
      let participant = joined.participant
      if (useClaimCode && claimToken.trim()) participant = (await claimHost(joined.gathering.id, claimToken.trim())).participant
      saveParticipant(inviteCode.trim(), participant || null)
      await goTo(gatheringUrl(inviteCode.trim()))
    } catch { setError('Could not join this gathering. Check the invitation and try again.') }
    finally { setBusy(false) }
  }
  if (!getToken()) return <PageShell eyebrow='Join' title='Log in to join' description='Use your account before joining a gathering.'>
    <Button className='button' onClick={() => void goTo(loginUrl(code))}>Log in or create account</Button>
  </PageShell>
  return <PageShell eyebrow='Join' title='Join an active gathering' description='Choose a gathering to jump straight into its menu workspace.'>
    {loading && <Text className='empty-note'>Loading active gatherings...</Text>}
    {!loading && active.length === 0 && !error && <Text className='empty-note'>No active gatherings are open right now.</Text>}
    {active.map(item => <View className='menu-row' key={item.id}>
      <Text className='menu-row-title'>{item.title}</Text>
      {item.description && <Text className='body-copy'>{item.description}</Text>}
      <View className='meta-row'><StatusPill status={item.status} /><Text className='muted'>{item.item_count} dishes</Text><Text className='muted'>{item.participant_count} people joined</Text></View>
      <Text className='muted'>Locks at {formatDateTime(item.expires_at)}</Text>
      <Button className='button' disabled={busy} onClick={() => void join(item.invite_code)}>{busy ? 'Joining...' : 'Join gathering'}</Button>
    </View>)}
    <View className='section-card'>
      <Text className='section-title'>Have an invitation code?</Text>
      <Text className='body-copy'>Use the code from your host to open a specific gathering.</Text>
      <View className='field-group'><Text className='field-label'>Invitation code</Text><Input className='field' value={code} placeholder='Invitation code' onInput={e => setCode(e.detail.value)} /></View>
      <View className='field-group'><Text className='field-label'>Host claim code (optional)</Text><Input className='field' value={claimToken} placeholder='For the host only' onInput={e => setClaimToken(e.detail.value)} /></View>
      <Button className='button secondary' disabled={busy || !code.trim()} onClick={() => void join(code, true)}>Open invitation</Button>
    </View>
    {error && <Notice message={error} />}
  </PageShell>
}
