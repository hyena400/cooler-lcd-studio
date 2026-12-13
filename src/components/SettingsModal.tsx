import { useLocale, type Language } from "../lib/i18n";
import { X } from 'lucide-react';
import type { AppSettings, DisplayProfile, SensorSnapshot } from '../types';

interface SettingsModalProps {
  settings: AppSettings;
  sensors: SensorSnapshot;
  profiles: DisplayProfile[];
  onSave: (next: AppSettings) => void;
  onClose: () => void;
}

export function SettingsModal({
  settings,
  sensors,
  profiles,
  onSave,
  onClose,
}: SettingsModalProps) {
  const { t, language, setLanguage } = useLocale();
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()} style={{ width: 480 }}>
        <div
          style={{
            display: 'flex',
            justifyContent: 'space-between',
            alignItems: 'center',
            marginBottom: 14,
          }}
        >
          <h2 style={{ margin: 0, fontSize: 15 }}>{t("Настройки")}</h2>
          <button className="btn btn-icon" onClick={onClose}>
            <X size={14} />
          </button>
        </div>

        <div className="field">
          <label htmlFor="interface-language">{t("Язык интерфейса")}</label>
          <select className="select" id="interface-language" value={language}
            onChange={event => setLanguage(event.target.value as Language)}>
            <option value="ru">Русский</option>
            <option value="en">English</option>
            <option value="zh-CN">简体中文</option>
          </select>
        </div>

        <div className="field">
          <label>{t("Модель экрана (если автоопределение ошиблось)")}</label>
          <select
            className="select"
            value={settings.model_override_id ?? ''}
            onChange={(e) =>
              onSave({
                ...settings,
                model_override_id: e.target.value || null,
              })
            }
          >
            <option value="">{t("Автоопределение по USB handshake")}</option>
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} ({p.width}×{p.height})
              </option>
            ))}
          </select>
        </div>

        <label className="checkbox-row">
          <span>{t("Запускать вместе с Windows")}</span>
          <input
            type="checkbox"
            checked={settings.autostart}
            onChange={(e) => onSave({ ...settings, autostart: e.target.checked })}
          />
        </label>

        <label className="checkbox-row">
          <span>{t("Сворачивать в трей при закрытии (выгружает WebView2)")}</span>
          <input
            type="checkbox"
            checked={settings.minimize_to_tray}
            onChange={(e) =>
              onSave({ ...settings, minimize_to_tray: e.target.checked })
            }
          />
        </label>

        <label className="checkbox-row">
          <span>{t("Снижать до 1 FPS в полноэкранных играх")}</span>
          <input
            type="checkbox"
            checked={settings.throttle_on_fullscreen}
            onChange={(e) =>
              onSave({ ...settings, throttle_on_fullscreen: e.target.checked })
            }
          />
        </label>

        <section>
          <h3 className="section-title" style={{ marginTop: 16 }}>{t("AI Токены")}</h3>
          <p className="quota-note">{t("Виджеты появляются при запуске сервиса и получении лимитов. Проверка раз в секунду только для запущенных приложений. Claude использует кэш Claude Code.")}</p>
          {sensors.quota_error && <p role="alert" style={{ color: 'var(--danger)' }}>
            {t("Ошибка ai_quota.json ·")} {sensors.quota_error}
          </p>}
        </section>
      </div>
    </div>
  );
}
