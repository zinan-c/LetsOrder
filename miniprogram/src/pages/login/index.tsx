import { useState } from 'react'
import Taro, { useRouter } from '@tarojs/taro'
import { Button, Input, Text, View } from '@tarojs/components'
import { login, register } from '../../api/auth'
import { saveSession } from '../../stores/session'
import { goTo, joinUrl } from '../../utils/navigation'
import { Notice } from '../../components/Notice'

export default function LoginPage() {
  const { params } = useRouter()
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [displayName, setDisplayName] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function submit(mode: 'login' | 'register') {
    setBusy(true); setError('')
    try {
      const result = mode === 'login' ? await login(username.trim(), password) : await register(displayName.trim(), params.inviteCode)
      saveSession(result.token, result.user)
      if (result.generated_password) {
        await Taro.showModal({ title: '请保存登录信息', content: `用户名：${result.user.username}\n密码：${result.generated_password}`, showCancel: false })
      }
      if (params.inviteCode) await goTo(joinUrl(params.inviteCode))
      else await Taro.reLaunch({ url: '/pages/index/index' })
    } catch { setError('登录或注册失败，请检查输入后重试') }
    finally { setBusy(false) }
  }
  return <View className='page'><Text className='title'>登录</Text>
    <Input className='field' placeholder='用户名' value={username} onInput={e => setUsername(e.detail.value)} />
    <Input className='field' password placeholder='密码' value={password} onInput={e => setPassword(e.detail.value)} />
    <Button className='button' disabled={busy || !username.trim() || !password} onClick={() => void submit('login')}>登录</Button>
    <Text className='title'>首次使用</Text>
    <Input className='field' placeholder='你的称呼' value={displayName} onInput={e => setDisplayName(e.detail.value)} />
    <Button disabled={busy || !displayName.trim()} onClick={() => void submit('register')}>注册</Button>
    {error && <Notice message={error} />}
  </View>
}
