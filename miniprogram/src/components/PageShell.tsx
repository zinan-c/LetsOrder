import Taro from '@tarojs/taro'
import { Text, View } from '@tarojs/components'
import type { ReactNode } from 'react'
import { getUser } from '../stores/session'

type Section = 'initiate' | 'menus' | 'setting'

export function PageShell({ eyebrow, title, description, section, children }: {
  eyebrow: string
  title: string
  description?: string
  section?: Section
  children: ReactNode
}) {
  const isAdmin = getUser()?.role === 'admin'
  const open = (target: Section) => {
    if (target === section) return
    const url = target === 'initiate' ? '/packages/admin/create' : target === 'setting' ? '/pages/settings/index' : '/pages/index/index'
    if (target === 'menus') void Taro.reLaunch({ url })
    else void Taro.redirectTo({ url })
  }
  return <View className='page'>
    <View className='site-header'>
      <Text className='brand'>LetsOrder</Text>
      <View className='site-nav'>
        {isAdmin && <Text className={`nav-link${section === 'initiate' ? ' active' : ''}`} onClick={() => open('initiate')}>Initiate</Text>}
        <Text className={`nav-link${section === 'menus' ? ' active' : ''}`} onClick={() => open('menus')}>Menus</Text>
        {getUser() && <Text className={`nav-link${section === 'setting' ? ' active' : ''}`} onClick={() => open('setting')}>Setting</Text>}
      </View>
    </View>
    <View className='page-card'>
      <Text className='eyebrow'>{eyebrow}</Text>
      <Text className='page-title'>{title}</Text>
      {description && <Text className='lead'>{description}</Text>}
      {children}
    </View>
  </View>
}
