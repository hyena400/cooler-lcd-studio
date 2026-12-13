import { useLocale } from "../lib/i18n";
import { Power, Settings, ShieldAlert } from 'lucide-react';
import type { DisplayStatus } from '../types';

interface TopBarProps {
  themeName: string;
  screenOff: boolean;
  cpuTempUnavailable: boolean;
  status: DisplayStatus;
  onNameChange: (name: string) => void;
  onToggleScreenOff: () => void;
  onEnableCpuSensors: () => void;
  onOpenSettings: () => void;
}

export function TopBar({
  themeName,
  screenOff,
  cpuTempUnavailable,
  status,
  onNameChange,
  onToggleScreenOff,
  onEnableCpuSensors,
  onOpenSettings,
}: TopBarProps) {
  const { t } = useLocale();
  return (
    <header className="topbar">
      <div className="topbar-left">
        <input
          className="theme-title-input"
          value={themeName}
          onChange={(e) => onNameChange(e.target.value)}
          aria-label={t("Название темы")}
        />
        <button
          className="btn"
          style={
            screenOff
              ? {
                  background: 'rgba(255, 124, 112, 0.2)',
                  borderColor: 'rgba(255, 124, 112, 0.55)',
                  color: 'var(--danger)',
                }
              : undefined
          }
          onClick={onToggleScreenOff}
          title={screenOff ? t("Включить дисплей СЖО") : t("Полностью выключить дисплей СЖО")}
        >
          <Power size={14} />
          {screenOff ? t("Включить экран") : t("Выключить экран")}
        </button>
      </div>

      <div className="topbar-center">
        <div className="status-pill tabular" title={t(status.error ?? 'Подключено')}>
          <span className={`status-dot ${status.connected ? 'connected' : ''}`} />
          <span>{status.model_name}</span>
          <span>·</span>
          <span>
            {status.width}×{status.height}
          </span>
          <span>·</span>
          <span>{screenOff ? t("Выкл") : `${Math.round(status.fps)} FPS`}</span>
        </div>
      </div>

      <div className="topbar-right">
        {cpuTempUnavailable && (
          <button
            className="btn"
            style={{ borderColor: 'rgba(255, 192, 72, 0.5)', color: 'var(--warn)' }}
            onClick={onEnableCpuSensors}
            title={t("Перезапустить от имени администратора для чтения температуры CPU")}
          >
            <ShieldAlert size={14} /> {t("Включить CPU °C")} </button>
        )}
        <button className="btn btn-icon" onClick={onOpenSettings} title={t("Настройки")}>
          <Settings size={15} />
        </button>
      </div>
    </header>
  );
}
