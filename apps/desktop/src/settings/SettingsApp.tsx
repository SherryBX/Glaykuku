import { useT } from '../i18n';

export function SettingsApp() {
  const t = useT();

  return (
    <main className="gk-settings-root">
      <h1>{t('settings.title')}</h1>
    </main>
  );
}
