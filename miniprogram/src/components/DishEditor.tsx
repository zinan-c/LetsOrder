import { useEffect, useState } from 'react'
import { Button, Input, Picker, Text, Textarea, View } from '@tarojs/components'
import type { DishRecommendation, MenuItem, MenuItemStatus } from '../../../shared/contracts'
import { categoryOptions, unitOptions } from '../../../shared/dishOptions'
import { listDishRecommendations, type MenuDraft } from '../api/gatherings'

const statuses: MenuItemStatus[] = ['planned', 'prepared', 'done', 'cancelled']
const labels = ['Planned', 'Prepared', 'Done', 'Cancelled']

export function DishEditor({ item, defaultOwner, ownerOptions, inline = false, busy, onCancel, onSave }: {
  item: MenuItem | null
  defaultOwner: string
  ownerOptions: string[]
  inline?: boolean
  busy: boolean
  onCancel: () => void
  onSave: (draft: MenuDraft) => void
}) {
  const [name, setName] = useState(item?.name || '')
  const [category, setCategory] = useState(item?.category || 'Main')
  const [quantity, setQuantity] = useState(String(item?.quantity || 1))
  const [unit, setUnit] = useState(item?.unit || 'plates')
  const [owner, setOwner] = useState(item?.owner_name || defaultOwner)
  const [referenceUrl, setReferenceUrl] = useState(item?.reference_url || '')
  const [note, setNote] = useState(item?.note || '')
  const [status, setStatus] = useState<MenuItemStatus>(item?.status || 'planned')
  const [recommendations, setRecommendations] = useState<DishRecommendation[]>([])
  const [loadingRecommendations, setLoadingRecommendations] = useState(false)
  useEffect(() => {
    setName(item?.name || '')
    setCategory(item?.category || 'Main')
    setQuantity(String(item?.quantity || 1))
    setUnit(item?.unit || 'plates')
    setOwner(item?.owner_name || defaultOwner)
    setReferenceUrl(item?.reference_url || '')
    setNote(item?.note || '')
    setStatus(item?.status || 'planned')
  }, [item, defaultOwner])
  useEffect(() => {
    if (!owner.trim()) { setRecommendations([]); setLoadingRecommendations(false); return }
    let active = true
    setLoadingRecommendations(true)
    const timer = setTimeout(() => {
      void listDishRecommendations(owner.trim()).then(result => { if (active) setRecommendations(result.recommendations) })
        .catch(() => { if (active) setRecommendations([]) })
        .finally(() => { if (active) setLoadingRecommendations(false) })
    }, 300)
    return () => { active = false; clearTimeout(timer) }
  }, [owner])
  function applyRecommendation(recommendation: DishRecommendation) {
    setName(recommendation.name)
    setCategory(recommendation.category || 'Main')
    setQuantity(String(recommendation.quantity))
    setUnit(recommendation.unit || 'plates')
    setReferenceUrl(recommendation.reference_url || '')
    setNote(recommendation.note || '')
  }
  const count = Number(quantity)
  const valid = name.trim().length > 0 && Number.isInteger(count) && count > 0
  const categories = category && !categoryOptions.includes(category) ? [...categoryOptions, category] : categoryOptions
  const units = unit && !unitOptions.includes(unit) ? [...unitOptions, unit] : unitOptions
  const owners = Array.from(new Set([...ownerOptions, owner].filter(value => value && value !== 'suite-admin')))
  return <View className={inline ? 'dish-editor-inline' : 'section-card'}>
    <Text className='card-kicker'>Menu workspace</Text>
    <Text className='section-title'>{item ? 'Edit item' : 'Add dish'}</Text>
    <View className='field-group'><Text className='field-label'>Dish name</Text><Input className='field' value={name} placeholder='Dish name' onInput={e => setName(e.detail.value)} /></View>
    <View className='field-group'><Text className='field-label'>Category</Text><Picker mode='selector' range={categories} value={Math.max(0, categories.indexOf(category))} onChange={e => setCategory(categories[Number(e.detail.value)])}><View className='field picker-field'>{category || 'Main'}</View></Picker></View>
    <View className='field-group'><Text className='field-label'>Quantity</Text><Input className='field' type='number' value={quantity} placeholder='1' onInput={e => setQuantity(e.detail.value)} /></View>
    <View className='field-group'><Text className='field-label'>Unit</Text><Picker mode='selector' range={units} value={Math.max(0, units.indexOf(unit))} onChange={e => setUnit(units[Number(e.detail.value)])}><View className='field picker-field'>{unit || 'plates'}</View></Picker></View>
    <View className='field-group'><Text className='field-label'>Chef</Text><Picker mode='selector' range={owners} value={Math.max(0, owners.indexOf(owner))} onChange={e => setOwner(owners[Number(e.detail.value)])}><View className='field picker-field'>{owner || 'Choose a Chef'}</View></Picker></View>
    <View className='field-group'><Text className='field-label'>Reference link</Text><Input className='field' value={referenceUrl} placeholder='https://...' onInput={e => setReferenceUrl(e.detail.value)} /></View>
    <View className='field-group'><Text className='field-label'>Note</Text><Textarea className='field' value={note} placeholder='Optional notes' onInput={e => setNote(e.detail.value)} /></View>
    <View className='field-group'><Text className='field-label'>Status</Text><Picker mode='selector' range={labels} value={statuses.indexOf(status)} onChange={e => setStatus(statuses[Number(e.detail.value)])}><View className='field picker-field'>{labels[statuses.indexOf(status)]}</View></Picker></View>
    <View className='field-group'><Text className='card-kicker'>Recommend</Text><Text className='section-title'>{owner.trim() ? `${owner.trim()}'s dishes` : 'Choose a Chef'}</Text>
      {loadingRecommendations ? <Text className='field-label'>Loading recommendations...</Text> : recommendations.length ? recommendations.map(recommendation => <View className='section-card' key={recommendation.dish_key} onClick={() => applyRecommendation(recommendation)}>
        <Text className='field-label'>{recommendation.name}</Text><Text className='card-kicker'>{recommendation.category || 'Other'} · {recommendation.quantity} {recommendation.unit || ''}</Text>
        <Text className='card-kicker'>{recommendation.average_rating ? `★ ${recommendation.average_rating.toFixed(1)} · ${recommendation.rating_count} ratings` : 'No rating yet'}</Text>
      </View>) : <Text className='field-label'>No previous dishes for this Chef yet.</Text>}
    </View>
    <View className='action-row'>
      <Button className='button' disabled={busy || !valid} onClick={() => onSave({ name: name.trim(), category: category.trim(), quantity: count, unit: unit.trim(), owner_name: owner.trim(), reference_url: referenceUrl.trim(), note: note.trim(), status })}>{busy ? 'Saving...' : 'Save item'}</Button>
      <Button className='button ghost' disabled={busy} onClick={onCancel}>Cancel</Button>
    </View>
  </View>
}
