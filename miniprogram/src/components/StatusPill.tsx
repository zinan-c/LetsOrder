import { Text } from '@tarojs/components'
import type { GatheringStatus, MenuItemStatus } from '../../../shared/contracts'

const label: Record<GatheringStatus | MenuItemStatus, string> = {
  draft: 'Draft', active: 'Active', locked: 'Locked', archived: 'Archived',
  planned: 'Planned', prepared: 'Prepared', done: 'Done', cancelled: 'Cancelled'
}

export function StatusPill({ status }: { status: GatheringStatus | MenuItemStatus }) {
  const tone = status === 'prepared' ? ' green' : status === 'locked' || status === 'archived' || status === 'done' ? ' neutral' : status === 'cancelled' ? ' red' : ''
  return <Text className={`status-pill${tone}`}>{label[status]}</Text>
}
