import { useLocale } from "../lib/i18n";
import { Download, Power, Settings } from 'lucide-react';
import type { DisplayStatus, UpdateInfo } from '../types';

interface TopBarProps {
  themeName: string;
  appVersion: string;
  screenOff: boolean;
  status: DisplayStatus;
  updateInfo: UpdateInfo | null;
  updating: boolean;
  onNameChange: (name: string) => void;
  onToggleScreenOff: () => void;
  onInstallUpdate: () => void;
  onOpenSettings: () => void;
}

export function TopBar({
  themeName,
  appVersion,
  screenOff,
  status,
  updateInfo,
  updating,
  onNameChange,
  onToggleScreenOff,
  onInstallUpdate,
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
        {updateInfo?.update_available && (
          <button
            className="btn"
            style={{
              background: 'rgba(94, 227, 168, 0.16)',
              borderColor: 'rgba(94, 227, 168, 0.5)',
              color: '#74e2bd',
            }}
            disabled={updating}
            onClick={updateInfo.download_url ? onInstallUpdate : onOpenSettings}
            title={t("Обновить с GitHub")}
          >
            <Download size={14} />
            {updating ? t("Обновление…") : `${t("Обновить")} ${updateInfo.latest_version}`}
          </button>
        )}
        <button
          className="btn tabular"
          style={{ color: 'var(--text-2)', fontSize: 12, paddingInline: 10 }}
          onClick={onOpenSettings}
          title={t("Обновления (GitHub)")}
        >
          {updateInfo?.current_version ?? appVersion}
        </button>
        <button className="btn btn-icon" onClick={onOpenSettings} title={t("Настройки")}>
          <Settings size={15} />
        </button>
      </div>
    </header>
  );
}
