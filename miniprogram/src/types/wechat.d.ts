declare const wx: {
  cloud: {
    init(options: { env: string; traceUser?: boolean }): void
    callContainer(options: {
      config: { env: string }
      path: string
      method: string
      header: Record<string, string>
      data?: unknown
      dataType?: 'json' | 'text'
      responseType?: 'text' | 'arraybuffer'
    }): Promise<{ statusCode: number; data: unknown }>
  }
}
