import { Text } from '@tarojs/components'
export function Notice({ message }: { message: string }) {
  return <Text className='error'>{message}</Text>
}
