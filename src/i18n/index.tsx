import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  type ReactNode,
} from "react";
import { en } from "./en";
import { HDFS_READER_ACCEPTANCE_ENABLED } from "../diagnostics/hdfsReaderAcceptanceFlag";
import { hdfsReaderAcceptanceEn } from "./hdfsReaderAcceptance.en";
import { SELECTED_PLUGIN_MESSAGES, type PluginMessages } from "./plugins.generated";
import { createFormatters, type Formatters } from "../format";

/** The application's keys and every declared plugin's own keys. */
export type MessageKey = keyof typeof en | keyof PluginMessages | keyof typeof hdfsReaderAcceptanceEn;
export type Catalog = Record<MessageKey, string>;

/**
 * The application's catalog with the build-selected plugins' messages
 * (`plugins/formats/<id>/i18n/`). An unselected plugin's keys are typed but
 * absent; no code of an unselected plugin is built to name them.
 */
export const messages = {
  ...en, ...SELECTED_PLUGIN_MESSAGES,
  ...(HDFS_READER_ACCEPTANCE_ENABLED ? hdfsReaderAcceptanceEn : {}),
} as Catalog;

/** A message key named by data (a plugin manifest), checked against the catalog. */
export function isMessageKey(value: string): value is MessageKey {
  return Object.hasOwn(messages, value);
}

const catalogs = { en: messages } satisfies Record<string, Catalog>;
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
    // An unselected plugin's key is typed but absent: it reads as itself.
    (key: MessageKey, params?: MessageParams) => interpolate(catalog[key] ?? key, params),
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
