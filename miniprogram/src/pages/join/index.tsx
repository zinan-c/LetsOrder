import { useState } from 'react'
import { useRouter } from '@tarojs/taro'
import { Button, Input, Text, View } from '@tarojs/components'
import { claimHost, joinByInviteCode } from '../../api/gatherings'
import { getToken, saveParticipant } from '../../stores/session'
import { gatheringUrl, goTo, loginUrl } from '../../utils/navigation'
import { Notice } from '../../components/Notice'

export default function JoinPage() {
  const { params } = useRouter()
  const [code, setCode] = useState(params.inviteCode || '')
  const [claimToken, setClaimToken] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function join() {
    const inviteCode = code.trim()
    if (!inviteCode) return
    if (!getToken()) { await goTo(loginUrl(inviteCode)); return }
    setBusy(true); setError('')
    try {
      const joined = await joinByInviteCode(inviteCode)
      const participant = claimToken.trim()
        ? (await claimHost(joined.gathering.id, claimToken.trim())).participant
        : joined.participant
      saveParticipant(inviteCode, participant || null)
      await goTo(gatheringUrl(inviteCode))
    } catch { setError('加入失败，请检查邀请码或登录状态') }
    finally { setBusy(false) }
  }
  return <View className='page'><Text className='title'>加入聚餐</Text>
    <Input className='field' placeholder='输入邀请码' value={code} onInput={e => setCode(e.detail.value)} />
    <Input className='field' placeholder='主持人认领码（可选）' value={claimToken} onInput={e => setClaimToken(e.detail.value)} />
    <Button className='button' disabled={busy || !code.trim()} onClick={() => void join()}>加入</Button>
    {error && <Notice message={error} />}
  </View>
}
