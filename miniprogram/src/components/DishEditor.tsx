import { useEffect, useState } from 'react'
import { Button, Input, Picker, Text, Textarea, View } from '@tarojs/components'
import type { MenuItem, MenuItemStatus } from '../../../shared/contracts'
import type { MenuDraft } from '../api/gatherings'

const statuses: MenuItemStatus[] = ['planned', 'prepared', 'done', 'cancelled']
const labels = ['计划中', '已备好', '已完成', '已取消']

export function DishEditor({ item, defaultOwner, busy, onCancel, onSave }: {
  item: MenuItem | null
  defaultOwner: string
  busy: boolean
  onCancel: () => void
  onSave: (draft: MenuDraft) => void
}) {
  const [name, setName] = useState(item?.name || '')
  const [category, setCategory] = useState(item?.category || '')
  const [quantity, setQuantity] = useState(String(item?.quantity || 1))
  const [unit, setUnit] = useState(item?.unit || '份')
  const [owner, setOwner] = useState(item?.owner_name || defaultOwner)
  const [referenceUrl, setReferenceUrl] = useState(item?.reference_url || '')
  const [note, setNote] = useState(item?.note || '')
  const [status, setStatus] = useState<MenuItemStatus>(item?.status || 'planned')
  useEffect(() => {
    setName(item?.name || '')
    setCategory(item?.category || '')
    setQuantity(String(item?.quantity || 1))
    setUnit(item?.unit || '份')
    setOwner(item?.owner_name || defaultOwner)
    setReferenceUrl(item?.reference_url || '')
    setNote(item?.note || '')
    setStatus(item?.status || 'planned')
  }, [item, defaultOwner])
  const count = Number(quantity)
  const valid = name.trim().length > 0 && Number.isInteger(count) && count > 0
  return <View className='card'>
    <Text className='title'>{item ? '编辑菜品' : '添加菜品'}</Text>
    <Input className='field' placeholder='菜名（必填）' value={name} onInput={e => setName(e.detail.value)} />
    <Input className='field' placeholder='分类' value={category} onInput={e => setCategory(e.detail.value)} />
    <Input className='field' type='number' placeholder='数量' value={quantity} onInput={e => setQuantity(e.detail.value)} />
    <Input className='field' placeholder='单位' value={unit} onInput={e => setUnit(e.detail.value)} />
    <Input className='field' placeholder='负责人' value={owner} onInput={e => setOwner(e.detail.value)} />
    <Input className='field' placeholder='参考链接（可选）' value={referenceUrl} onInput={e => setReferenceUrl(e.detail.value)} />
    <Textarea className='field' placeholder='备注' value={note} onInput={e => setNote(e.detail.value)} />
    <Picker mode='selector' range={labels} value={statuses.indexOf(status)} onChange={e => setStatus(statuses[Number(e.detail.value)])}>
      <View className='field'>状态：{labels[statuses.indexOf(status)]}</View>
    </Picker>
    <Button className='button' disabled={busy || !valid} onClick={() => onSave({ name: name.trim(), category: category.trim(), quantity: count, unit: unit.trim(), owner_name: owner.trim(), reference_url: referenceUrl.trim(), note: note.trim(), status })}>保存</Button>
    <Button disabled={busy} onClick={onCancel}>取消</Button>
  </View>
}
