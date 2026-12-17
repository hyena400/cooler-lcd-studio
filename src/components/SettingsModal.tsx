import { useEffect, useState } from 'react';
import { useLocale, type Language } from "../lib/i18n";
import { Copy, Download, RefreshCw, ShieldAlert, X } from 'lucide-react';
import { getDiagnostics, stopTrcc } from '../lib/ipc';
import type { AppSettings, DisplayProfile, HardwareDiagnostics, SensorSnapshot, Theme, UpdateInfo } from '../types';

interface SettingsModalProps {
  settings: AppSettings;
  appVersion: string;
  sensors: SensorSnapshot;
  profiles: DisplayProfile[];
  themes: Theme[];
  updateInfo: UpdateInfo | null;
  checkingUpdate: boolean;
  updating: boolean;
  updateStatus: string | null;
  onCheckUpdates: () => void;
  onInstallUpdate: () => void;
  onSave: (next: AppSettings) => void;
  onClose: () => void;
}

export function SettingsModal({
  settings,
  appVersion,
  sensors,
  profiles,
  themes,
  updateInfo,
  checkingUpdate,
  updating,
  updateStatus,
  onCheckUpdates,
  onInstallUpdate,
  onSave: saveSettings,
  onClose,
}: SettingsModalProps) {
  const { t, language, setLanguage } = useLocale();
  const [diag, setDiag] = useState<HardwareDiagnostics | null>(null);
  const [apiKey, setApiKey] = useState(settings.openrouter_api_key ?? '');
  const onSave = (value: AppSettings) => saveSettings({ ...value, openrouter_api_key: apiKey.trim() });
  const [copiedDiag, setCopiedDiag] = useState(false);

  const refreshDiag = () => {
    void getDiagnostics().then(setDiag).catch(() => {});
  };

  useEffect(() => {
    refreshDiag();
  }, []);

  const handleCopyDiagnostics = () => {
    if (!diag) return;
    const report = [
      `Cooler LCD Studio ${updateInfo?.current_version ?? appVersion}`,
      `CPU: ${diag.cpu_vendor} (${diag.cpu_temp_source})`,
      `GPU: ${diag.gpu_backend}${diag.gpu_name ? ` — ${diag.gpu_name}` : ''}`,
      `USB Screens: ${diag.usb_screens.length ? diag.usb_screens.map(s => `${s.vid}:${s.pid} [${s.transport}] ${s.product}`).join(', ') : 'none'}`,
      `TRCC running: ${diag.trcc_processes.length ? diag.trcc_processes.join(', ') : 'no'}`,
      `Runtime: FFmpeg=${diag.has_ffmpeg ? 'ok' : 'no'}, Python=${diag.has_python ? 'ok' : 'no'}, PawnIO=${diag.has_pawnio ? 'ok' : 'no'}, Thermi=${diag.has_thermi ? 'ok' : 'no'}`,
    ].join('\n');
    void navigator.clipboard?.writeText(report).then(() => {
      setCopiedDiag(true);
      window.setTimeout(() => setCopiedDiag(false), 1800);
    });
  };

  const handleStopTrcc = async () => {
    await stopTrcc();
    refreshDiag();
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()} style={{ width: 500, maxHeight: '88vh', overflowY: 'auto' }}>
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
          <span>{t("Снижать до 1 FPS в полноэкранных играх")}</span>
          <input
            type="checkbox"
            checked={settings.throttle_on_fullscreen}
            onChange={(e) =>
              onSave({ ...settings, throttle_on_fullscreen: e.target.checked })
            }
          />
        </label>

        <label className="checkbox-row">
          <span>{t("Проверять обновления при запуске")}</span>
          <input
            type="checkbox"
            checked={settings.auto_check_updates ?? true}
            onChange={(e) =>
              onSave({ ...settings, auto_check_updates: e.target.checked })
            }
          />
        </label>

        <section>
          <h3 className="section-title" style={{ marginTop: 16, marginBottom: 8 }}>
            {t("ИИ-расстановка виджетов (OpenRouter)")}
          </h3>
          <div className="card" style={{ gap: 8 }}>
            <div className="field">
              <label>{t("API-ключ OpenRouter")}</label>
              <input
                type="password"
                className="input"
                placeholder="sk-or-v1-..."
                autoComplete="off"
                value={apiKey}
                onChange={e => setApiKey(e.currentTarget.value)}
                onBlur={(e) => {
                  const key = e.currentTarget.value.trim();
                  if (key !== settings.openrouter_api_key) onSave({ ...settings, openrouter_api_key: key });
                }}
              />
            </div>
            <div className="field">
              <label>{t("Бесплатная модель")}</label>
              <select
                className="select"
                value={settings.openrouter_model ?? 'openrouter/free'}
                onChange={(e) =>
                  onSave({ ...settings, openrouter_model: e.target.value })
                }
              >
                <option value="nvidia/nemotron-3.5-super-vl:free">NVIDIA Nemotron 3.5 Super VL</option>
                <option value="nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free">NVIDIA Nemotron 3 Nano Omni 30B</option>
                <option value="google/gemma-4-26b-a4b-it:free">Google Gemma 4 26B</option>
                <option value="google/gemma-4-31b-it:free">Google Gemma 4 31B</option>
                <option value="openrouter/free">OpenRouter Auto Free</option>
              </select>
            </div>
          </div>
        </section>

        <section>
          <h3 className="section-title" style={{ marginTop: 16, marginBottom: 8 }}>
            {t("Умные режимы")}
          </h3>
          <div className="card" style={{ gap: 10 }}>
            <label className="checkbox-row" style={{ margin: 0 }}>
              <span>{t("Ночной режим (приглушать или выключать экран ночью)")}</span>
              <input
                type="checkbox"
                checked={settings.night_mode_enabled ?? false}
                onChange={(e) =>
                  onSave({ ...settings, night_mode_enabled: e.target.checked })
                }
              />
            </label>
            {settings.night_mode_enabled && (
              <>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  <div className="field">
                    <div className="field-label">
                      <span>{t("Начало ночи (час)")}</span>
                      <span className="field-value tabular">{settings.night_start_hour ?? 23}:00</span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={23}
                      value={settings.night_start_hour ?? 23}
                      onChange={(e) =>
                        onSave({ ...settings, night_start_hour: Number(e.target.value) })
                      }
                    />
                  </div>
                  <div className="field">
                    <div className="field-label">
                      <span>{t("Конец ночи (час)")}</span>
                      <span className="field-value tabular">{settings.night_end_hour ?? 8}:00</span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={23}
                      value={settings.night_end_hour ?? 8}
                      onChange={(e) =>
                        onSave({ ...settings, night_end_hour: Number(e.target.value) })
                      }
                    />
                  </div>
                </div>
                <div className="field">
                  <div className="field-label">
                    <span>{t("Яркость ночью (0% = полностью выключить)")}</span>
                    <span className="field-value tabular">{settings.night_brightness ?? 15}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={80}
                    value={settings.night_brightness ?? 15}
                    onChange={(e) =>
                      onSave({ ...settings, night_brightness: Number(e.target.value) })
                    }
                  />
                </div>
              </>
            )}

            <div className="field">
              <div className="field-label">
                <span>{t("Выключать экран, если не трогать ПК")}</span>
              </div>
              <select
                className="select"
                value={settings.idle_sleep_minutes ?? 0}
                onChange={(e) =>
                  onSave({ ...settings, idle_sleep_minutes: Number(e.target.value) })
                }
              >
                <option value={0}>{t("Никогда (всегда включён)")}</option>
                <option value={5}>{t("Через 5 минут")}</option>
                <option value={10}>{t("Через 10 минут")}</option>
                <option value={15}>{t("Через 15 минут")}</option>
                <option value={30}>{t("Через 30 минут")}</option>
              </select>
            </div>

            <label className="checkbox-row" style={{ margin: 0 }}>
              <span>{t("Автопереключение на игровую тему в играх")}</span>
              <input
                type="checkbox"
                checked={settings.game_profile_enabled ?? false}
                onChange={(e) =>
                  onSave({ ...settings, game_profile_enabled: e.target.checked })
                }
              />
            </label>
            {settings.game_profile_enabled && (
              <select
                className="select"
                value={settings.game_theme_id ?? ''}
                onChange={(e) =>
                  onSave({ ...settings, game_theme_id: e.target.value || null })
                }
              >
                <option value="">{t("Выберите тему для игр…")}</option>
                {themes.map((th) => (
                  <option key={th.id} value={th.id}>
                    {th.name}
                  </option>
                ))}
              </select>
            )}

            <label className="checkbox-row" style={{ margin: 0 }}>
              <span>{t("Карусель тем (автосмена экранов)")}</span>
              <input
                type="checkbox"
                checked={settings.carousel_enabled ?? false}
                onChange={(e) =>
                  onSave({ ...settings, carousel_enabled: e.target.checked })
                }
              />
            </label>
            {settings.carousel_enabled && (
              <>
                <div className="field">
                  <div className="field-label">
                    <span>{t("Менять тему каждые")}</span>
                    <span className="field-value tabular">
                      {settings.carousel_interval_secs ?? 15} {t("сек")}
                    </span>
                  </div>
                  <input
                    type="range"
                    min={5}
                    max={120}
                    step={5}
                    value={settings.carousel_interval_secs ?? 15}
                    onChange={(e) =>
                      onSave({ ...settings, carousel_interval_secs: Number(e.target.value) })
                    }
                  />
                </div>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  {themes.map((th) => {
                    const selected = (settings.carousel_theme_ids ?? []).includes(th.id);
                    return (
                      <label key={th.id} className="checkbox-row" style={{ margin: 0, fontSize: 12 }}>
                        <span>{th.name}</span>
                        <input
                          type="checkbox"
                          checked={selected}
                          onChange={(e) => {
                            const prev = settings.carousel_theme_ids ?? [];
                            const next = e.target.checked
                              ? [...prev, th.id]
                              : prev.filter((id) => id !== th.id);
                            onSave({ ...settings, carousel_theme_ids: next });
                          }}
                        />
                      </label>
                    );
                  })}
                </div>
              </>
            )}
          </div>
        </section>

        <section>
          <h3 className="section-title" style={{ marginTop: 16 }}>{t("Обновления (GitHub)")}</h3>
          <p className="quota-note" style={{ marginBottom: 8 }}>
            hyena400/cooler-lcd-studio · {updateInfo?.current_version ?? appVersion}
          </p>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <button
              className="btn"
              disabled={checkingUpdate || updating}
              onClick={onCheckUpdates}
            >
              <RefreshCw size={13} />
              {checkingUpdate ? t("Проверка…") : t("Проверить обновления")}
            </button>
            {updateInfo?.update_available && updateInfo.download_url && (
              <button
                className="btn btn-ok"
                disabled={updating}
                onClick={onInstallUpdate}
              >
                <Download size={13} />
                {updating ? t("Обновление…") : `${t("Обновить")} ${updateInfo.latest_version}`}
              </button>
            )}
          </div>
          {updateStatus && (
            <p className="quota-note" style={{ marginTop: 8 }}>
              {updateStatus}
            </p>
          )}
        </section>

        <section>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 16, marginBottom: 8 }}>
            <h3 className="section-title">{t("Диагностика железа")}</h3>
            <div style={{ display: 'flex', gap: 6 }}>
              <button className="btn" onClick={refreshDiag} title={t("Обновить")}>
                <RefreshCw size={12} />
              </button>
              <button className="btn" onClick={handleCopyDiagnostics} disabled={!diag}>
                <Copy size={12} />
                {copiedDiag ? t("Скопировано") : t("Копировать отчёт")}
              </button>
            </div>
          </div>
          {diag && (
            <div className="card" style={{ gap: 6, fontSize: 12 }}>
              <div className="field-label">
                <span>CPU</span>
                <span className="field-value">{diag.cpu_vendor} · {diag.cpu_temp_source}</span>
              </div>
              <div className="field-label">
                <span>GPU</span>
                <span className="field-value">{diag.gpu_backend}{diag.gpu_name ? ` · ${diag.gpu_name}` : ''}</span>
              </div>
              <div className="field-label">
                <span>USB Thermalright</span>
                <span className="field-value">
                  {diag.usb_screens.length
                    ? diag.usb_screens.map(s => `${s.vid}:${s.pid} (${s.transport})`).join(', ')
                    : t("Не найден")}
                </span>
              </div>
              <div className="field-label">
                <span>{t("Беспроводные устройства (BT / донглы)")}</span>
                <span className="field-value">
                  {diag.wireless_batteries && diag.wireless_batteries.length
                    ? diag.wireless_batteries.map(b => `${b.name}: ${Math.round(b.percent)}%`).join(', ')
                    : t("Не найдены")}
                </span>
              </div>
              <div className="field-label">
                <span>{t("Компоненты")}</span>
                <span className="field-value">
                  FFmpeg {diag.has_ffmpeg ? '✓' : '—'} · PawnIO {diag.has_pawnio ? '✓' : '—'} · Thermi {diag.has_thermi ? '✓' : '—'}
                </span>
              </div>
              {diag.trcc_processes.length > 0 && (
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, marginTop: 4, color: 'var(--danger)' }}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                    <ShieldAlert size={13} />
                    {t("Конфликт: запущен TRCC")} ({diag.trcc_processes.join(', ')})
                  </span>
                  <button className="btn btn-danger" onClick={() => void handleStopTrcc()}>
                    {t("Закрыть TRCC")}
                  </button>
                </div>
              )}
            </div>
          )}
        </section>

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
