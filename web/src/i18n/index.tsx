import React, { createContext, useCallback, useContext, useMemo, useState } from 'react';
import en from './en';

/**
 * 界面语言。取值即 localStorage 中保存的内容，也是 <html lang> 的依据。
 */
export type Locale = 'zh-CN' | 'en-US';

/**
 * 语言偏好在 localStorage 中的键名。缺省或取值非法时使用中文。
 */
export const LOCALE_STORAGE_KEY = 'webstudio.locale';

/**
 * 可选语言。label 前缀为国旗，用于顶部语言切换下拉框。
 */
export const LOCALES: { value: Locale; label: string }[] = [
  { value: 'zh-CN', label: '🇨🇳 中文' },
  { value: 'en-US', label: '🇺🇸 English' },
];

/**
 * 默认语言：中文。
 */
export const DEFAULT_LOCALE: Locale = 'zh-CN';

const isLocale = (value: unknown): value is Locale => LOCALES.some((item) => item.value === value);

/**
 * 从 localStorage 读取语言偏好。读取失败（隐私模式、被禁用等）或取值非法时回落到默认语言。
 */
export const loadLocale = (): Locale => {
  try {
    const saved = window.localStorage.getItem(LOCALE_STORAGE_KEY);
    return isLocale(saved) ? saved : DEFAULT_LOCALE;
  } catch {
    return DEFAULT_LOCALE;
  }
};

/**
 * 当前语言。模块级变量，供组件之外的代码（如接口服务、格式化函数）在调用时取得正确语言；
 * 组件内通过 useI18n 订阅变化并重新渲染。
 */
let currentLocale: Locale = loadLocale();

/**
 * 翻译函数。以中文原文作为键：中文环境原样返回，英文环境查找 en 字典，找不到则回落为原文。
 * 占位符写作 {name}，通过 params 替换；未提供的占位符保持原样。
 * @param key 中文原文
 * @param params 占位符的值，例如 t('共 {n} 条', { n: 3 })
 */
export const t = (key: string, params?: Record<string, string | number>): string => {
  const text = currentLocale === 'en-US' ? en[key] ?? key : key;
  if (!params) {
    return text;
  }
  return text.replace(/\{(\w+)\}/g, (matched, name: string) =>
    Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : matched,
  );
};

interface II18nContext {
  /** 当前语言 */
  locale: Locale;
  /** 切换语言，并写入 localStorage */
  setLocale: (next: Locale) => void;
  /** 翻译函数，与模块级 t 相同，但会随语言变化触发组件重新渲染 */
  t: typeof t;
}

const I18nContext = createContext<II18nContext>({
  locale: currentLocale,
  setLocale: () => {},
  t,
});

/**
 * 语言上下文。包裹整个应用，初始语言取自 localStorage。
 */
export const I18nProvider = ({ children }: { children: React.ReactNode }) => {
  const [locale, setLocaleState] = useState<Locale>(currentLocale);

  const setLocale = useCallback((next: Locale) => {
    if (!isLocale(next)) {
      return;
    }
    currentLocale = next;
    try {
      window.localStorage.setItem(LOCALE_STORAGE_KEY, next);
    } catch {
      // 无法写入时仅影响下次打开的记忆，本次切换仍然生效
    }
    document.documentElement.lang = next === 'en-US' ? 'en' : 'zh-CN';
    setLocaleState(next);
  }, []);

  const value = useMemo(() => ({ locale, setLocale, t }), [locale, setLocale]);

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

/**
 * 组件内使用的语言 hook。语言切换时组件会重新渲染，因此 t 的结果会随之更新。
 */
export const useI18n = () => useContext(I18nContext);

// 初始化时同步 <html lang>，与 localStorage 中的偏好保持一致
document.documentElement.lang = currentLocale === 'en-US' ? 'en' : 'zh-CN';
