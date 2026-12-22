import { useState } from 'react'
import Taro from '@tarojs/taro'
import { Button, Input, Picker, Text, Textarea, View } from '@tarojs/components'
import { createGathering } from '../../api/gatherings'
import { Notice } from '../../components/Notice'
import { PageShell } from '../../components/PageShell'
import { getUser, saveHostClaim } from '../../stores/session'
import { localDate } from '../../utils/datetime'

const tomorrow = () => localDate(new Date(Date.now() + 24 * 60 * 60 * 1000))

export default function CreateGatheringPage() {
  const [title, setTitle] = useState('')
  const [description, setDescription] = useState('')
  const [hostName, setHostName] = useState('')
  const [date, setDate] = useState(tomorrow())
  const [time, setTime] = useState('18:00')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [createdCode, setCreatedCode] = useState('')
  const [createdClaim, setCreatedClaim] = useState('')
  const isSystemAdminHostName = hostName.trim() === 'suite-admin'
  async function submit() {
    if (createdCode || busy) return
    if (getUser()?.role !== 'admin') { setError('Only administrators can create gatherings.'); return }
    const expiresAt = new Date(`${date}T${time}:00`)
    if (!title.trim() || !hostName.trim() || !Number.isFinite(expiresAt.getTime()) || expiresAt.getTime() <= Date.now()) {
      setError('Enter a title, host name, and future menu deadline.'); return
    }
    if (isSystemAdminHostName) { setError('This is the system administrator account name. Use a different host name.'); return }
    setBusy(true); setError('')
    let result: Awaited<ReturnType<typeof createGathering>>
    try {
      result = await createGathering({ title: title.trim(), description: description.trim(), host_name: hostName.trim(), expires_at: expiresAt.toISOString() })
      if (!result?.gathering?.invite_code || !result.access_token) throw new Error('Missing gathering or host claim code')
    } catch (cause) {
      console.error('Gathering creation did not return a usable response', cause)
      setError('Creation was not confirmed. Check the menus list before trying again to avoid a duplicate.')
      setBusy(false)
      return
    }
    setCreatedCode(result.gathering.invite_code)
    setCreatedClaim(result.access_token)
    try { saveHostClaim(result.gathering.invite_code, result.access_token) }
    catch { setError('Gathering created, but the host claim code could not be saved on this device. Copy it below.'); setBusy(false); return }
    try { await Taro.redirectTo({ url: `/packages/admin/index?inviteCode=${encodeURIComponent(result.gathering.invite_code)}` }) }
    catch { setError('Gathering created. Open its host controls below.') }
    finally { setBusy(false) }
  }
  return <PageShell eyebrow='Gathering menu' title='Create a GATHERING' description='Start a gathering, invite family members, and let everyone help shape the menu before it locks.' section='initiate'>
    <View className='field-group'><Text className='field-label'>Gathering title</Text><Input className='field' value={title} placeholder='Saturday hotpot night' onInput={e => setTitle(e.detail.value)} /></View>
    <View className='field-group'><Text className='field-label'>Host name</Text><Input className='field' value={hostName} placeholder='Aunt May' onInput={e => setHostName(e.detail.value)} />{isSystemAdminHostName && <Text className='error'>This is the system administrator account name.</Text>}</View>
    <View className='field-group'><Text className='field-label'>Menu editing expires at</Text><View className='toolbar'>
      <Picker mode='date' value={date} onChange={e => setDate(e.detail.value)}><View className='field picker-field'>{date}</View></Picker>
      <Picker mode='time' value={time} onChange={e => setTime(e.detail.value)}><View className='field picker-field'>{time}</View></Picker>
    </View></View>
    <View className='field-group'><Text className='field-label'>Description</Text><Textarea className='field' value={description} placeholder='Tell people what kind of meal this is.' onInput={e => setDescription(e.detail.value)} /></View>
    {!createdCode && <Button className='button' disabled={busy || !title.trim() || !hostName.trim() || isSystemAdminHostName} onClick={() => void submit()}>{busy ? 'Creating invitation...' : 'Create invitation'}</Button>}
    {error && <Notice message={error} />}
    {createdCode && <View className='result-panel'><Text className='section-title'>Your invitation is ready</Text><Text className='body-copy' userSelect>Code: {createdCode}</Text><Text className='body-copy' userSelect>Host claim code: {createdClaim}</Text><Button className='button secondary' onClick={() => void Taro.redirectTo({ url: `/packages/admin/index?inviteCode=${encodeURIComponent(createdCode)}` })}>Open host controls</Button></View>}
  </PageShell>
}
