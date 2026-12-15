import { en } from './en.ts'

export const locale = 'en-US'

export function t(key: keyof typeof en, params?: Record<string, string | number>): string {
  return (en[key] ?? key).replace(/\{(\w+)\}/g, (placeholder, name: string) =>
    params && Object.hasOwn(params, name) ? String(params[name]) : placeholder,
  )
}
