import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh } from '@tarojs/taro'
import { Button, Text, View } from '@tarojs/components'
import type { GatheringListItem } from '../../../../shared/contracts'
import { listGatherings } from '../../api/gatherings'
import { getMe, logout } from '../../api/auth'
import { clearSession, getToken, getUser } from '../../stores/session'
import { gatheringUrl, goTo, joinUrl, loginUrl } from '../../utils/navigation'
import { Notice } from '../../components/Notice'

export default function HomePage() {
  const [items, setItems] = useState<GatheringListItem[]>([])
  const [error, setError] = useState('')
  const [user, setUser] = useState(getUser())
  const refresh = useCallback(async () => {
    if (!getToken()) { setUser(null); setItems([]); return }
    try {
      setUser((await getMe()).user)
      setItems((await listGatherings()).gatherings)
      setError('')
    } catch { setUser(getUser()); setError('聚餐加载失败，请下拉重试') }
  }, [])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  return <View className='page'>
    <Text className='title'>一起点菜</Text>
    <Button className='button' onClick={() => void goTo(joinUrl())}>输入邀请码加入</Button>
    {!user && <Button onClick={() => void goTo(loginUrl())}>登录或注册</Button>}
    {user?.role === 'admin' && <Button onClick={() => void goTo('/packages/admin/create')}>创建聚餐</Button>}
    {user && <Button size='mini' onClick={() => { void logout().catch(() => {}).finally(() => { clearSession(); setUser(null); setItems([]) }) }}>退出登录</Button>}
    {error && <Notice message={error} />}
    {items.map(item => <View className='card' key={item.id} onClick={() => void goTo(gatheringUrl(item.invite_code))}>
      <Text className='title'>{item.title}</Text><Text className='muted'>{item.item_count} 道菜 · {item.participant_count} 人参与</Text>
    </View>)}
  </View>
}
