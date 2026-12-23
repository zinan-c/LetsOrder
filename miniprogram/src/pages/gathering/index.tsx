import { Fragment, useCallback, useEffect, useState } from 'react'
import Taro, { useDidShow, usePullDownRefresh, useRouter, useShareAppMessage } from '@tarojs/taro'
import { Button, Picker, Text, View } from '@tarojs/components'
import type { Gathering, MenuItem, MenuItemStatus, Participant } from '../../../../shared/contracts'
import { ApiError } from '../../api/client'
import { createMenuItem, getGathering, joinByInviteCode, listMenuItems, listParticipants, updateMenuItem, type MenuDraft } from '../../api/gatherings'
import { DishEditor } from '../../components/DishEditor'
import { Notice } from '../../components/Notice'
import { PageShell } from '../../components/PageShell'
import { StatusPill } from '../../components/StatusPill'
import { getParticipant, getToken, getUser, saveParticipant } from '../../stores/session'
import { formatDateTime } from '../../utils/datetime'
import { goTo, loginUrl } from '../../utils/navigation'

const statusValues: Array<'all' | MenuItemStatus> = ['all', 'planned', 'prepared', 'done', 'cancelled']
const statusLabels = ['All', 'Planned', 'Prepared', 'Done', 'Cancelled']

export default function GatheringPage() {
  const { params } = useRouter()
  const code = params.inviteCode || ''
  const [gathering, setGathering] = useState<Gathering | null>(null)
  const [participant, setParticipant] = useState<Participant | null>(() => getParticipant(code))
  const [items, setItems] = useState<MenuItem[]>([])
  const [participants, setParticipants] = useState<Participant[]>([])
  const [editing, setEditing] = useState<MenuItem | null | undefined>(undefined)
  const [conflict, setConflict] = useState<{ latest: MenuItem; draft: MenuDraft } | null>(null)
  const [statusFilter, setStatusFilter] = useState<'all' | MenuItemStatus>('all')
  const [categoryFilter, setCategoryFilter] = useState('All')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [feedback, setFeedback] = useState('')
  const activeEditor = editing === null ? 'add' : editing?.id
  useEffect(() => {
    if (!activeEditor) return
    Taro.nextTick(() => {
      void Taro.pageScrollTo({
        selector: activeEditor === 'add' ? '#add-dish-anchor' : `#dish-${activeEditor}`,
        offsetTop: -4,
        duration: 220,
      })
    })
  }, [activeEditor])
  const refresh = useCallback(async () => {
    if (!code) { setError('Missing invitation code.'); return }
    if (!getToken()) { await goTo(loginUrl(code)); return }
    try {
      const joined = await joinByInviteCode(code)
      saveParticipant(code, joined.participant || null)
      setParticipant(joined.participant || null)
      const detail = await getGathering(code)
      setGathering(detail.gathering)
      const [menu, people] = await Promise.all([listMenuItems(detail.gathering.id), listParticipants(detail.gathering.id)])
      setItems(menu.menu_items)
      setParticipants(people.participants)
      setError('')
    } catch (cause) {
      if (cause instanceof ApiError && cause.status === 401) await goTo(loginUrl(code))
      else setError('Could not load this gathering. Check the invitation or pull down to retry.')
    }
  }, [code])
  useDidShow(() => { void refresh(); Taro.showShareMenu({ withShareTicket: false }) })
  usePullDownRefresh(() => { void refresh().finally(() => Taro.stopPullDownRefresh()) })
  useShareAppMessage(() => ({ title: gathering?.title || 'LetsOrder', path: `/pages/join/index?inviteCode=${encodeURIComponent(code)}` }))

  async function save(draft: MenuDraft) {
    if (!gathering || !participant || editing === undefined) return
    setBusy(true); setError('')
    try {
      if (editing) await updateMenuItem(editing, participant.id, draft)
      else await createMenuItem(gathering.id, participant.id, draft)
      setEditing(undefined)
      await refresh()
    } catch (cause) {
      if (cause instanceof ApiError && cause.status === 409) {
        const body = cause.body as { latest_menu_item?: MenuItem } | null
        if (editing && body?.latest_menu_item) {
          setConflict({ latest: body.latest_menu_item, draft })
          setItems(previous => previous.map(item => item.id === editing.id ? body.latest_menu_item! : item))
        } else setError('This dish changed elsewhere. Refresh and review the latest version.')
      } else if (cause instanceof ApiError && cause.status === 403) {
        setEditing(undefined); await refresh(); setError('Menu editing is locked.')
      } else setError('Could not save this dish. Please try again.')
    } finally { setBusy(false) }
  }
  async function useMine() {
    if (!conflict || !participant) return
    setBusy(true); setError('')
    try {
      await updateMenuItem(conflict.latest, participant.id, conflict.draft)
      setConflict(null); setEditing(undefined); await refresh()
    } catch (cause) {
      if (cause instanceof ApiError && cause.status === 409) {
        const body = cause.body as { latest_menu_item?: MenuItem } | null
        if (body?.latest_menu_item) setConflict({ ...conflict, latest: body.latest_menu_item })
        else setError('The dish changed again. Please refresh before saving.')
      } else setError('Could not save your changes. Please try again.')
    } finally { setBusy(false) }
  }
  async function copyInvite() {
    try { await Taro.setClipboardData({ data: code }); setFeedback('Invitation code copied') }
    catch { setError('Could not copy the invitation code.') }
  }
  async function copyReference(url: string) {
    try { await Taro.setClipboardData({ data: url }); setFeedback('Reference link copied') }
    catch { setError('Could not copy the reference link.') }
  }
  const editable = !!gathering && gathering.status === 'active' && !gathering.is_locked && new Date(gathering.expires_at).getTime() > Date.now()
  const categories = ['All', ...Array.from(new Set(items.map(item => item.category || 'Other'))).sort()]
  const ownerOptions = Array.from(new Set([
    ...participants.map(person => person.display_name),
    getUser()?.display_name,
    editing?.owner_name,
  ].filter((name): name is string => Boolean(name && name !== 'suite-admin'))))
  const filtered = items.filter(item => editing?.id === item.id || ((statusFilter === 'all' || item.status === statusFilter) && (categoryFilter === 'All' || (item.category || 'Other') === categoryFilter))).sort((a, b) => Number(a.status === 'cancelled') - Number(b.status === 'cancelled'))
  return <PageShell eyebrow={`Menu workspace · ${code}`} title={gathering?.title || 'Menu workspace'} description='Add dishes, claim prep work, and keep the family menu tidy before it locks.'>
    {error && <Notice message={error} />}
    {feedback && <Text className='success'>{feedback}</Text>}
    {gathering && <View>
      <View className='result-panel'>
        <StatusPill status={gathering.status} />
        <Text className='section-title'>{gathering.title}</Text>
        {gathering.description && <Text className='body-copy'>{gathering.description}</Text>}
        <Text className='muted'>Menu will lock at {formatDateTime(gathering.expires_at)}.</Text>
        <Text className='muted' userSelect>Invitation code: {code}</Text>
        <View className='action-row'>
          <Button className='button small ghost' onClick={() => void copyInvite()}>Copy</Button>
          <Button className='button small secondary' openType='share'>Share</Button>
          {(participant?.role === 'host' || getUser()?.role === 'admin') && <Button className='button small secondary' onClick={() => void goTo(`/packages/admin/index?inviteCode=${encodeURIComponent(code)}`)}>On Track</Button>}
          {(gathering.status === 'locked' || gathering.status === 'archived') && <Button className='button small secondary' onClick={() => void goTo(`/packages/review/index?inviteCode=${encodeURIComponent(code)}`)}>Review</Button>}
        </View>
      </View>
      <View className='toolbar'>
        <Picker mode='selector' range={statusLabels} value={statusValues.indexOf(statusFilter)} onChange={e => setStatusFilter(statusValues[Number(e.detail.value)])}><View className='field picker-field'>Status: {statusLabels[statusValues.indexOf(statusFilter)]}</View></Picker>
        <Picker mode='selector' range={categories} value={Math.max(0, categories.indexOf(categoryFilter))} onChange={e => setCategoryFilter(categories[Number(e.detail.value)])}><View className='field picker-field'>Category: {categoryFilter}</View></Picker>
      </View>
      <Text className='muted'>{editable ? `Menu locks ${formatDateTime(gathering.expires_at)}` : 'Menu editing is locked'}</Text>
      <View id='add-dish-anchor'>
        <Button className='button' disabled={!editable || !participant || busy} onClick={() => { setEditing(editing === null ? undefined : null); setConflict(null) }}>{gathering.status === 'archived' ? 'Gathering archived' : !editable ? 'Menu locked' : editing === null ? 'Close add form' : 'Add dish'}</Button>
        {editable && !participant && getUser()?.role === 'admin' && <Text className='muted'>Admin can manage this gathering, but dishes must be edited by participants.</Text>}
      </View>
      {editing === null && <View className='add-dish-editor'><DishEditor item={null} defaultOwner={getUser()?.display_name || ''} ownerOptions={ownerOptions} busy={busy} onCancel={() => setEditing(undefined)} onSave={draft => void save(draft)} /></View>}
      {filtered.map(item => <Fragment key={item.id}><View id={`dish-${item.id}`} className={`dish-card${editing?.id === item.id ? ' editing' : ''}`}>
        <Text className='card-kicker'>{item.category || 'Other'}</Text>
        <Text className='dish-name'>{item.name}</Text>
        <Text className='body-copy'>{item.quantity} {item.unit || 'plates'}</Text>
        <Text className='muted'>Chef: {item.owner_name || 'Unassigned'}</Text>
        {item.note && <Text className='muted'>{item.note}</Text>}
        <View className='action-row'><StatusPill status={item.status} />
          {item.reference_url && <Button className='button small secondary' onClick={() => void copyReference(item.reference_url || '')}>Ref Link</Button>}
          {editable && participant && <Button className='button small ghost' onClick={() => { setEditing(editing?.id === item.id ? undefined : item); setConflict(null) }}>{editing?.id === item.id ? 'Close editor' : 'Edit item'}</Button>}
        </View>
      </View>
        {editing?.id === item.id && <View className='dish-editor-panel'>
          {conflict && <View className='dish-editor-inline'>
            <Text className='card-kicker'>Conflict detected</Text><Text className='section-title'>This dish changed while you were editing</Text>
            <Text className='body-copy'>Review the latest version or overwrite it with your changes.</Text>
            <View className='menu-row'><Text className='field-label'>Latest</Text><Text>{conflict.latest.name} · {conflict.latest.quantity} {conflict.latest.unit} · {conflict.latest.status}</Text></View>
            <View className='menu-row'><Text className='field-label'>Your change</Text><Text>{conflict.draft.name} · {conflict.draft.quantity} {conflict.draft.unit} · {conflict.draft.status}</Text></View>
            <View className='action-row'>
              <Button className='button' onClick={() => { setEditing(conflict.latest); setConflict(null); setError('Loaded the latest dish. Review it before saving.') }}>Use latest</Button>
              <Button className='button danger' disabled={busy} onClick={() => void useMine()}>{busy ? 'Saving...' : 'Use mine'}</Button>
              <Button className='button ghost' onClick={() => setConflict(null)}>Cancel</Button>
            </View>
          </View>}
          <View style={{ display: conflict ? 'none' : 'block' }}><DishEditor item={editing} defaultOwner={getUser()?.display_name || ''} ownerOptions={ownerOptions} inline busy={busy} onCancel={() => setEditing(undefined)} onSave={draft => void save(draft)} /></View>
        </View>}
      </Fragment>)}
      {filtered.length === 0 && <Text className='empty-note'>No dishes match these filters.</Text>}
      <Button className='button ghost' onClick={() => void refresh()}>Refresh menu</Button>
    </View>}
  </PageShell>
}
