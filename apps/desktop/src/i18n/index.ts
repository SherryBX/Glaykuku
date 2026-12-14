import en from './en.json';
import zhCN from './zh-CN.json';
import { useBarStore } from '../state/barStore';

export type Locale = 'zh-CN' | 'en';
export type MessageKey = keyof typeof zhCN;

const dictionaries: Record<Locale, Record<string, string>> = {
  'zh-CN': zhCN,
  en,
};

export function translate(key: string, locale: Locale = 'zh-CN'): string {
  const value = dictionaries[locale][key] ?? dictionaries['zh-CN'][key];
  if (value !== undefined) {
    return value;
  }
  if (import.meta.env.DEV) {
    console.warn(`[glaykuku:i18n] missing translation key "${key}" for locale "${locale}"`);
  }
  return key;
}

export function useT(): (key: MessageKey) => string {
  const locale = useBarStore((state) => state.locale);
  return (key: MessageKey) => translate(key, locale);
}
