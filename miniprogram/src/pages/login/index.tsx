import { useState } from 'react'
import Taro, { useRouter } from '@tarojs/taro'
import { Button, Input, Text, View } from '@tarojs/components'
import { login, register } from '../../api/auth'
import { saveSession } from '../../stores/session'
import { goTo, joinUrl } from '../../utils/navigation'
import { Notice } from '../../components/Notice'
import { PageShell } from '../../components/PageShell'

export default function LoginPage() {
  const { params } = useRouter()
  const [mode, setMode] = useState<'login' | 'register'>('login')
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [displayName, setDisplayName] = useState('')
  const [generated, setGenerated] = useState<{ username: string; password: string } | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function continueToMenu() {
    if (params.inviteCode) await goTo(joinUrl(params.inviteCode))
    else await Taro.reLaunch({ url: '/pages/index/index' })
  }
  async function submit() {
    if (busy) return
    setBusy(true); setError('')
    try {
      const result = mode === 'login' ? await login(username.trim(), password) : await register(displayName.trim(), params.inviteCode)
      saveSession(result.token, result.user)
      setPassword('')
      if (result.generated_password) {
        setGenerated({ username: result.user.username, password: result.generated_password })
      } else await continueToMenu()
    } catch { setError(mode === 'login' ? 'Login failed. Please check your username and password.' : 'Could not create your account. Please try again.') }
    finally { setBusy(false) }
  }
  if (generated) return <PageShell eyebrow='Account ready' title='Save your login' description='Your temporary password was generated for this account.'>
    <View className='result-panel'>
      <Text className='body-copy' userSelect>Username: {generated.username}</Text>
      <Text className='body-copy' userSelect>Password: {generated.password}</Text>
    </View>
    <Button className='button' onClick={() => void continueToMenu()}>Continue</Button>
  </PageShell>
  return <PageShell eyebrow={mode === 'login' ? 'Welcome back' : 'First time'} title={mode === 'login' ? 'Log in to LetsOrder' : 'Tell us who you are'} description={mode === 'login' ? 'Use your account before viewing or changing gathering menus.' : 'Enter your name and we will create your login for this gathering.'}>
    {mode === 'login' ? <View>
      <View className='field-group'><Text className='field-label'>Username</Text><Input className='field' value={username} placeholder='suite-admin' onInput={e => setUsername(e.detail.value)} /></View>
      <View className='field-group'><Text className='field-label'>Password</Text><Input className='field' password value={password} placeholder='Password' onInput={e => setPassword(e.detail.value)} /></View>
      {error && <Notice message={error} />}
      <Button className='button' disabled={busy || !username.trim() || !password} onClick={() => void submit()}>{busy ? 'Logging in...' : 'Log in'}</Button>
      <Button className='button ghost' onClick={() => { setMode('register'); setError('') }}>First time? Click here</Button>
    </View> : <View>
      <View className='field-group'><Text className='field-label'>Your name</Text><Input className='field' value={displayName} placeholder='Grandma Lin' onInput={e => setDisplayName(e.detail.value)} /></View>
      {error && <Notice message={error} />}
      <Button className='button' disabled={busy || !displayName.trim()} onClick={() => void submit()}>{busy ? 'Creating...' : 'Create account'}</Button>
      <Button className='button ghost' onClick={() => { setMode('login'); setError('') }}>Back to login</Button>
    </View>}
  </PageShell>
}
