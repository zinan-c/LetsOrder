import { useState } from 'react'
import Taro from '@tarojs/taro'
import { Button, Text, View } from '@tarojs/components'
import { logout } from '../../api/auth'
import { PageShell } from '../../components/PageShell'
import { clearSession, getUser } from '../../stores/session'

export default function SettingsPage() {
  const [busy, setBusy] = useState(false)
  const user = getUser()
  async function signOut() {
    setBusy(true)
    try { await logout() } catch { /* Clear the local session even when the service is unavailable. */ }
    clearSession()
    await Taro.reLaunch({ url: '/pages/login/index' })
  }
  return <PageShell eyebrow='Account Setting' title={user ? 'Manage your account' : 'Please log in'} description={user ? 'Your account for gathering menus.' : 'Account settings are available after login.'} section='setting'>
    {!user && <Button className='button' onClick={() => void Taro.redirectTo({ url: '/pages/login/index' })}>Log in</Button>}
    {user && <View>
      <View className='field-group'><Text className='field-label'>Username</Text><Text className='field'>{user.username}</Text></View>
      <View className='field-group'><Text className='field-label'>Display name</Text><Text className='field'>{user.display_name}</Text></View>
      <Button className='button ghost' disabled={busy} onClick={() => void signOut()}>{busy ? 'Logging out...' : 'Log out'}</Button>
    </View>}
  </PageShell>
}
