import Taro from '@tarojs/taro'
import { Button, Text, View } from '@tarojs/components'
import type { ReactNode } from 'react'

type Section = 'menus' | 'setting'

export function PageShell({ eyebrow, title, description, section, children }: {
  eyebrow: string
  title: string
  description?: string
  section?: Section
  children: ReactNode
}) {
  const open = (target: Section) => {
    if (target === section) return
    const url = target === 'setting' ? '/pages/settings/index' : '/pages/index/index'
    void Taro.reLaunch({ url })
  }
  return <View className='page'>
    <View className='site-header'>
      <Text className='brand'>LetsOrder</Text>
    </View>
    <View className='page-card'>
      <Text className='eyebrow'>{eyebrow}</Text>
      <Text className='page-title'>{title}</Text>
      {description && <Text className='lead'>{description}</Text>}
      {children}
    </View>
    <View className='bottom-nav'>
      <Button className={`bottom-nav-item${section === 'menus' ? ' active' : ''}`} onClick={() => open('menus')}>Menus</Button>
      <Button className={`bottom-nav-item${section === 'setting' ? ' active' : ''}`} onClick={() => open('setting')}>Setting</Button>
    </View>
  </View>
}
