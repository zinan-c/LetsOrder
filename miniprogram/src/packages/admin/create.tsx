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
  async function submit() {
    if (getUser()?.role !== 'admin') { setError('仅管理员可创建聚餐'); return }
    const expiresAt = new Date(`${date}T${time}:00`)
    if (!title.trim() || !hostName.trim() || !Number.isFinite(expiresAt.getTime()) || expiresAt.getTime() <= Date.now()) {
      setError('请填写标题、主持人和未来的截止时间'); return
    }
    setBusy(true); setError('')
    try {
      const result = await createGathering({ title: title.trim(), description: description.trim(), host_name: hostName.trim(), expires_at: expiresAt.toISOString() })
      const claim = await Taro.showModal({ title: '主持人认领码', content: `请私下发给主持人：${result.access_token}`, confirmText: '复制认领码', cancelText: '跳过' })
      if (claim.confirm) await Taro.setClipboardData({ data: result.access_token })
      await Taro.redirectTo({ url: gatheringUrl(result.gathering.invite_code) })
    } catch { setError('创建失败，请检查输入或稍后重试') }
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
    <Button className='button' disabled={busy || !title.trim() || !hostName.trim()} onClick={() => void submit()}>创建</Button>
  </View>
}
