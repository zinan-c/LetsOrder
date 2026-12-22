import { useEffect, useState } from 'react'
import Taro from '@tarojs/taro'
import { Button, Input, Text, View } from '@tarojs/components'
import type { User } from '../../../../shared/contracts'
import { listMembers, logout, updateAccount, updateMember } from '../../api/auth'
import { PageShell } from '../../components/PageShell'
import { clearSession, getUser, updateStoredUser } from '../../stores/session'

function MemberEditor({ member, onSaved }: { member: User; onSaved: () => void }) {
  const [displayName, setDisplayName] = useState(member.display_name)
  const [password, setPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  const isSystemAdmin = member.username === 'suite-admin'
  async function save() {
    if (!displayName.trim() || (password && password.length < 8)) { setMessage('Enter a name and a password of at least 8 characters.'); return }
    setBusy(true); setMessage('')
    try { await updateMember(member.id, { display_name: displayName, password: password || undefined }); setPassword(''); setMessage('Member updated.'); onSaved() }
    catch { setMessage('Could not update this member.') }
    finally { setBusy(false) }
  }
  return <View className='section-card'>
    <Text className='section-title'>{member.display_name}</Text><Text className='card-kicker'>{member.username} · {member.role}</Text>
    <View className='field-group'><Text className='field-label'>Display name</Text><Input className='field' disabled={isSystemAdmin} value={displayName} onInput={e => setDisplayName(e.detail.value)} /></View>
    <View className='field-group'><Text className='field-label'>New password</Text><Input className='field' disabled={isSystemAdmin} password value={password} placeholder='Leave blank to keep current password' onInput={e => setPassword(e.detail.value)} /></View>
    {isSystemAdmin && <Text className='field-label'>System admin credentials are managed by server configuration.</Text>}
    {!!message && <Text className={message === 'Member updated.' ? 'success' : 'error'}>{message}</Text>}
    <Button className='button' disabled={busy || isSystemAdmin} onClick={() => void save()}>{busy ? 'Saving...' : 'Save member'}</Button>
  </View>
}

export default function SettingsPage() {
  const [busy, setBusy] = useState(false)
  const [user, setUser] = useState(getUser())
  const [tab, setTab] = useState<'account' | 'members'>('account')
  const [displayName, setDisplayName] = useState(user?.display_name || '')
  const [password, setPassword] = useState('')
  const [members, setMembers] = useState<User[]>([])
  const [loadingMembers, setLoadingMembers] = useState(false)
  const [membersError, setMembersError] = useState(false)
  const [message, setMessage] = useState('')
  const isSystemAdmin = user?.username === 'suite-admin'
  async function refreshMembers() {
    setLoadingMembers(true); setMembersError(false)
    try { setMembers((await listMembers()).members) }
    catch { setMembersError(true) }
    finally { setLoadingMembers(false) }
  }
  useEffect(() => { if (tab === 'members' && user?.role === 'admin') void refreshMembers() }, [tab, user?.role])
  async function save() {
    if (!displayName.trim() || (password && password.length < 8)) { setMessage('Enter a name and a password of at least 8 characters.'); return }
    setBusy(true); setMessage('')
    try { const result = await updateAccount({ display_name: displayName, password: password || undefined }); updateStoredUser(result.user); setUser(result.user); setPassword(''); setMessage('Account updated.') }
    catch { setMessage('Could not update account settings.') }
    finally { setBusy(false) }
  }
  async function signOut() {
    setBusy(true)
    try { await logout() } catch { /* Clear the local session even when the service is unavailable. */ }
    clearSession()
    await Taro.reLaunch({ url: '/pages/login/index' })
  }
  return <PageShell eyebrow='Setting' title={user ? (tab === 'account' ? 'Manage your account' : 'Manage members') : 'Please log in'} description={user ? (tab === 'account' ? 'Update your display name or set a new password.' : 'Admin can update member display names or set temporary replacement passwords.') : 'Account settings are available after login.'} section='setting'>
    {!user && <Button className='button' onClick={() => void Taro.redirectTo({ url: '/pages/login/index' })}>Log in</Button>}
    {user && <View>
      <View className='action-row'><Button className={tab === 'account' ? 'button small' : 'button small ghost'} onClick={() => setTab('account')}>Account Setting</Button>{user.role === 'admin' && <Button className={tab === 'members' ? 'button small' : 'button small ghost'} onClick={() => setTab('members')}>Member Management</Button>}</View>
      <Button className='button ghost' disabled={busy} onClick={() => void signOut()}>{busy ? 'Logging out...' : 'Log out'}</Button>
      {tab === 'account' ? <View>
        <View className='field-group'><Text className='field-label'>Username</Text><Text className='field'>{user.username}</Text></View>
        <View className='field-group'><Text className='field-label'>Display name</Text><Input className='field' disabled={isSystemAdmin} value={displayName} onInput={e => setDisplayName(e.detail.value)} /></View>
        <View className='field-group'><Text className='field-label'>New password</Text><Input className='field' disabled={isSystemAdmin} password value={password} placeholder='Leave blank to keep current password' onInput={e => setPassword(e.detail.value)} /></View>
        {isSystemAdmin && <Text className='field-label'>System admin credentials are managed by server configuration.</Text>}
        {!!message && <Text className={message === 'Account updated.' ? 'success' : 'error'}>{message}</Text>}
        <View className='action-row'><Button className='button' disabled={busy || isSystemAdmin} onClick={() => void save()}>{busy ? 'Saving...' : 'Save changes'}</Button></View>
      </View> : <View>
        {loadingMembers && <Text className='field-label'>Loading members...</Text>}
        {membersError && <Text className='error'>Could not load member management.</Text>}
        {members.map(member => <MemberEditor key={member.id} member={member} onSaved={() => void refreshMembers()} />)}
      </View>}
    </View>}
  </PageShell>
}
