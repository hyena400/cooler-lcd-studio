import { useRef } from 'react';
import { useLocale } from "../lib/i18n";
import { Monitor, CircleHelp, Download, Moon, Power, Settings, Sun } from 'lucide-react';
import type { DisplayStatus, UpdateInfo } from '../types';

interface TopBarProps {
  themeName: string;
  appVersion: string;
  uiTheme: 'light' | 'dark';
  screenOff: boolean;
  status: DisplayStatus;
  updateInfo: UpdateInfo | null;
  updating: boolean;
  onNameChange: (name: string) => void;
  onToggleUiTheme: () => void;
  onToggleScreenOff: () => void;
  onInstallUpdate: () => void;
  onOpenSettings: () => void;
}

export function TopBar({
  themeName,
  appVersion,
  uiTheme,
  screenOff,
  status,
  updateInfo,
  updating,
  onNameChange,
  onToggleUiTheme,
  onToggleScreenOff,
  onInstallUpdate,
  onOpenSettings,
}: TopBarProps) {
  const { t } = useLocale();
  const help = useRef<HTMLDialogElement>(null);
  return (
    <header className="topbar">
      <div className="topbar-left">
        <span className="studio-mark" title="Cooler LCD Studio"><Monitor size={20} /></span>
        <input
          className="theme-title-input"
          value={themeName}
          onChange={(e) => onNameChange(e.target.value)}
          aria-label={t("Название темы")}
        />
        <button
          className={`btn ${screenOff ? 'btn-danger' : ''}`}
          onClick={onToggleScreenOff}
          title={screenOff ? t("Включить дисплей СЖО") : t("Полностью выключить дисплей СЖО")}
        >
          <Power size={13} />
          {screenOff ? t("Включить экран") : t("Выключить экран")}
        </button>
      </div>

      <div className="topbar-center">
        <button type="button" className="status-pill tabular" onClick={onOpenSettings}
          title={status.connected ? t("Настройки") : t("Проверьте USB-кабель и закройте TRCC. Нажмите для диагностики.")}>
          <span className={`status-dot ${status.connected && !screenOff ? 'ok' : ''}`} />
          {status.connected ? (
            <>
              <span>{status.model_name}</span>
              {!status.model_name.includes(`${status.width}×${status.height}`) && (
                <span>{status.width}×{status.height}</span>
              )}
              <span>·</span>
              <span>{screenOff ? t("Выкл") : status.paused ? t("Пауза") : `${Math.round(status.fps)} FPS`}</span>
            </>
          ) : <span>{t("СЖО не подключена · Предпросмотр")}</span>}
        </button>
      </div>

      <div className="topbar-right">
        <button type="button" className="btn" aria-label={t("Как начать")} title={t("Как начать")}
          onClick={() => help.current?.showModal()}>
          <CircleHelp size={15} /><span className="help-label">{t("Как начать")}</span>
        </button>
        <dialog ref={help} className="modal quick-help" aria-labelledby="quick-help-title">
          <h2 id="quick-help-title">{t("Как настроить экран СЖО")}</h2>
          <ol>
            <li><b>{t("Темы")}</b><p>{t("Откройте «Темы» слева и выберите «Создать тему». Начните с шаблона или оставьте только часы.")}</p></li>
            <li><b>{t("Фон")}</b><p>{t("Нажмите «Фон» под экраном. Справа выберите цвет, фото, GIF или видео. Там же меняются яркость и поворот.")}</p></li>
            <li><b>{t("Виджеты")}</b><p>{t("Добавьте виджет снизу. Выберите его на экране и перетащите. Замок слева фиксирует положение, а форму и цвет можно менять справа.")}</p></li>
            <li><b>{t("Сохранение")}</b><p>{t("Правки сохраняются автоматически. Для копии откройте «Темы» и нажмите «Сохранить тему в файл». Фон хранится отдельно.")}</p></li>
          </ol>
          <p className="help-note">{t("Пунктирные рамки видны только в редакторе. Музыка появляется при воспроизведении, батарея и лимиты — когда есть данные.")}</p>
          <form method="dialog"><button className="btn btn-primary">{t("Понятно")}</button></form>
        </dialog>
        {updateInfo?.update_available && (
          <button
            className="btn btn-ok"
            disabled={updating}
            onClick={updateInfo.download_url ? onInstallUpdate : onOpenSettings}
            title={t("Обновить с GitHub")}
          >
            <Download size={13} />
            {updating ? t("Обновление…") : `${t("Обновить")} ${updateInfo.latest_version}`}
          </button>
        )}
        <button
          className="btn btn-icon"
          onClick={onToggleUiTheme}
          title={uiTheme === 'light' ? t("Тёмная тема") : t("Светлая тема")}
          aria-label={uiTheme === 'light' ? t("Тёмная тема") : t("Светлая тема")}
        >
          {uiTheme === 'light' ? <Moon size={15} /> : <Sun size={15} />}
        </button>
        <button
          className="btn tabular"
          style={{ color: 'var(--text-2)', fontSize: 12, paddingInline: 9 }}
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
