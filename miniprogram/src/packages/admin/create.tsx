import { useState } from 'react'
import Taro from '@tarojs/taro'
import { Button, Input, Picker, Text, Textarea, View } from '@tarojs/components'
import { createGathering } from '../../api/gatherings'
import { Notice } from '../../components/Notice'
import { getUser } from '../../stores/session'
import { gatheringUrl } from '../../utils/navigation'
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
  const [created, setCreated] = useState<{ inviteCode: string; accessToken: string } | null>(null)
  async function openGathering(inviteCode: string) {
    try { await Taro.redirectTo({ url: gatheringUrl(inviteCode) }) }
    catch { setError('聚餐已创建，但页面跳转失败。请从下方进入聚餐。') }
  }
  async function submit() {
    if (created || busy) return
    if (getUser()?.role !== 'admin') { setError('仅管理员可创建聚餐'); return }
    const expiresAt = new Date(`${date}T${time}:00`)
    if (!title.trim() || !hostName.trim() || !Number.isFinite(expiresAt.getTime()) || expiresAt.getTime() <= Date.now()) {
      setError('请填写标题、主持人和未来的截止时间'); return
    }
    setBusy(true); setError('')
    let result: Awaited<ReturnType<typeof createGathering>>
    try {
      result = await createGathering({ title: title.trim(), description: description.trim(), host_name: hostName.trim(), expires_at: expiresAt.toISOString() })
      if (!result?.gathering?.invite_code || !result.access_token) throw new Error('创建响应缺少聚餐或认领码')
    } catch (cause) {
      console.error('创建聚餐未收到有效响应', cause)
      setError('未收到创建确认。请先到聚餐列表核对，避免重复创建。')
      setBusy(false)
      return
    }
    setCreated({ inviteCode: result.gathering.invite_code, accessToken: result.access_token })
    try {
      const claim = await Taro.showModal({ title: '主持人认领码', content: `请私下发给主持人：${result.access_token}`, confirmText: '复制认领码', cancelText: '跳过' })
      if (claim.confirm) {
        try { await Taro.setClipboardData({ data: result.access_token }) }
        catch { setError('聚餐已创建，但复制认领码失败。请从下方手动保存。'); return }
      }
      await openGathering(result.gathering.invite_code)
    } catch { setError('聚餐已创建，但认领码弹窗失败。请从下方手动保存。') }
    finally { setBusy(false) }
  }
  return <View className='page'><Text className='title'>创建聚餐</Text>
    <Input className='field' placeholder='聚餐标题' value={title} onInput={e => setTitle(e.detail.value)} />
    <Textarea className='field' placeholder='说明（可选）' value={description} onInput={e => setDescription(e.detail.value)} />
    <Input className='field' placeholder='主持人称呼' value={hostName} onInput={e => setHostName(e.detail.value)} />
    <Text className='muted'>菜单截止时间</Text>
    <Picker mode='date' value={date} onChange={e => setDate(e.detail.value)}><View className='field'>日期：{date}</View></Picker>
    <Picker mode='time' value={time} onChange={e => setTime(e.detail.value)}><View className='field'>时间：{time}</View></Picker>
    {error && <Notice message={error} />}
    {created && <View className='card'>
      <Text>聚餐已创建。邀请码：{created.inviteCode}</Text>
      <Text selectable>主持人认领码：{created.accessToken}</Text>
      <Button className='button' onClick={() => void openGathering(created.inviteCode)}>进入聚餐</Button>
    </View>}
    {!created && <Button className='button' disabled={busy || !title.trim() || !hostName.trim()} onClick={() => void submit()}>创建</Button>}
  </View>
}
