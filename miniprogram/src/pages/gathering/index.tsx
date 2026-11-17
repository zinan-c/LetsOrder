import { useCallback, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter } from '@tarojs/taro'
import { Button, Text, View } from '@tarojs/components'
import type { Gathering, MenuItem } from '../../../../shared/contracts'
import { getGathering, listMenuItems } from '../../api/gatherings'
import { Notice } from '../../components/Notice'
import { getToken } from '../../stores/session'
import { goTo, loginUrl } from '../../utils/navigation'

export default function GatheringPage() {
  const { params } = useRouter()
  const code = params.inviteCode || ''
  const [gathering, setGathering] = useState<Gathering | null>(null)
  const [items, setItems] = useState<MenuItem[]>([])
  const [error, setError] = useState('')
  const refresh = useCallback(async () => {
    if (!code) { setError('缺少邀请码'); return }
    if (!getToken()) { await goTo(loginUrl(code)); return }
    try {
      const detail = await getGathering(code)
      setGathering(detail.gathering)
      setItems((await listMenuItems(detail.gathering.id)).menu_items)
      setError('')
    } catch { setError('聚餐加载失败，请下拉重试') }
  }, [code])
  useDidShow(() => { void refresh() })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  return <View className='page'>
    <Text className='title'>{gathering?.title || '聚餐'}</Text>
    {gathering && <Text className='muted'>{gathering.is_locked ? '菜单已锁定' : '菜单编辑中'} · {items.length} 道菜</Text>}
    {error && <Notice message={error} />}
    {items.map(item => <View className='card' key={item.id}>
      <Text>{item.name}</Text><Text className='muted'>{item.quantity} {item.unit || '份'} · {item.owner_name || '待认领'}</Text>
    </View>)}
    <Button onClick={() => void refresh()}>刷新菜单</Button>
  </View>
}
