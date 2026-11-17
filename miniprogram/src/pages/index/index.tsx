import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh } from '@tarojs/taro'
import { Button, Text, View } from '@tarojs/components'
import type { GatheringListItem } from '../../../../shared/contracts'
import { listGatherings } from '../../api/gatherings'
import { getToken } from '../../stores/session'
import { gatheringUrl, goTo, joinUrl, loginUrl } from '../../utils/navigation'
import { Notice } from '../../components/Notice'

export default function HomePage() {
  const [items, setItems] = useState<GatheringListItem[]>([])
  const [error, setError] = useState('')
  const refresh = useCallback(async () => {
    if (!getToken()) return
    try { setItems((await listGatherings()).gatherings); setError('') }
    catch { setError('聚餐加载失败，请下拉重试') }
  }, [])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  return <View className='page'>
    <Text className='title'>一起点菜</Text>
    <Button className='button' onClick={() => void goTo(joinUrl())}>输入邀请码加入</Button>
    {!getToken() && <Button onClick={() => void goTo(loginUrl())}>登录或注册</Button>}
    {error && <Notice message={error} />}
    {items.map(item => <View className='card' key={item.id} onClick={() => void goTo(gatheringUrl(item.invite_code))}>
      <Text className='title'>{item.title}</Text><Text className='muted'>{item.item_count} 道菜 · {item.participant_count} 人参与</Text>
    </View>)}
  </View>
}
