import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  type ReactNode,
} from "react";
import { en } from "./en";
import { createFormatters, type Formatters } from "../format";

export type MessageKey = keyof typeof en;
export type Catalog = Record<MessageKey, string>;

/** A message key named by data (a plugin manifest), checked against the catalog. */
export function isMessageKey(value: string): value is MessageKey {
  return Object.hasOwn(en, value);
}

const catalogs = { en } satisfies Record<string, Catalog>;
export type Locale = keyof typeof catalogs;
type MessageParams = Record<string, string | number>;

interface I18nContextValue {
  locale: Locale;
  formats: Formatters;
  t(key: MessageKey, params?: MessageParams): string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

export function I18nProvider({
  locale = "en",
  children,
}: {
  locale?: Locale;
  children: ReactNode;
}) {
  const catalog = catalogs[locale];
  const formats = useMemo(() => createFormatters(locale), [locale]);
  const t = useCallback(
    (key: MessageKey, params?: MessageParams) => interpolate(catalog[key], params),
    [catalog],
  );
  const value = useMemo(() => ({ locale, formats, t }), [formats, locale, t]);

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n() {
  const value = useContext(I18nContext);
  if (!value) throw new Error("useI18n must be used inside I18nProvider");
  return value;
}

export function interpolate(template: string, params?: MessageParams) {
  if (!params) return template;
  return template.replace(/\{([A-Za-z][A-Za-z0-9]*)\}/g, (match, key: string) => {
    const value = params[key];
    return value === undefined ? match : String(value);
  });
}
