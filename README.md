# Cooler LCD Studio

[Русский](#русский) · [English](#english) · [简体中文](#简体中文)

## Русский

**Только для совместимых экранов СЖО Thermalright Vision.** Приложение управляет LCD-экраном по USB. Оно не поддерживает СЖО других брендов и не управляет помпой или вентиляторами.

Проверено на **Thermalright Mjolnir Vision**, экран **320×240**, USB ID **87AD:70DB**. Для других моделей Vision сверьте профиль с [каталогом дисплеев](src-tauri/src/device/catalog.rs). Совпадение бренда само по себе не гарантирует совместимость.

### Установка и запуск

1. Скачайте портативный `.exe` или установщик Windows x64 в разделе [Releases](https://github.com/hyena400/cooler-lcd-studio/releases).
2. Подключите LCD по USB и полностью закройте Thermalright TRCC, чтобы он освободил экран.
3. Откройте Cooler LCD Studio, выберите фон и добавьте виджеты. Темы сохраняются локально. В настройках слоя можно включить подложку на весь виджет и выбрать её цвет и прозрачность. Язык меняется в **Настройках → Язык интерфейса**.

Поддерживаются Windows 10 и 11 x64. Скачайте установщик из GitHub Releases, выберите русский, английский или упрощённый китайский и пройдите установку с подключением к интернету. Установщик подготовит WebView2, FFmpeg и Python. Для температуры CPU подтвердите запрос Windows на установку службы [Thermi](https://github.com/claudiopi/thermi) и оставьте включённым компонент PawnIO в её мастере. Для автоматических AI-лимитов войдите в соответствующие клиенты. Лимиты обновляются только для запущенных клиентов.

Темы и настройки хранятся в `%APPDATA%\com.thermalright.lcd.controller`. Личные темы, значения лимитов и данные входа не входят в поставку. Текущие сборки Windows не подписаны.

### Сборка из исходников

Понадобятся Node.js 20 или новее, Rust с инструментами MSVC, Visual Studio Build Tools с компонентом «Разработка классических приложений на C++» и WebView2. Используйте [команды сборки](#build-commands).

## English

**For compatible Thermalright Vision liquid-cooler LCDs only.** This app controls the LCD over USB. It does not support coolers from other brands or control the pump or fans.

Tested on the **Thermalright Mjolnir Vision**, **320×240**, USB ID **87AD:70DB**. Check the [display profile catalog](src-tauri/src/device/catalog.rs) for other Vision models. The Thermalright brand alone does not guarantee compatibility.

### Get started

1. Download the portable `.exe` or the Windows x64 installer from [Releases](https://github.com/hyena400/cooler-lcd-studio/releases).
2. Connect the LCD over USB and quit Thermalright TRCC completely so it releases the display.
3. Open Cooler LCD Studio, choose a background, and add widgets. Themes are saved locally. Layer settings let you enable a full-widget backdrop and choose its color and transparency. Switch languages under **Settings → Interface language**.

Requires Windows 10 or 11 x64. Download the installer from GitHub Releases, choose English, Russian, or Simplified Chinese, and complete setup with an internet connection. Setup prepares WebView2, FFmpeg, and Python. For CPU temperature, approve the Windows prompt to install the [Thermi sensor service](https://github.com/claudiopi/thermi) and leave PawnIO selected in its installer. Sign in to the corresponding clients to enable automatic AI quota readings. Quotas refresh only while those clients are running.

Themes and settings are stored under `%APPDATA%\com.thermalright.lcd.controller`. The app distribution excludes personal themes, quota data, and credentials. Current Windows builds are unsigned.

### Build from source

Install Node.js 20 or newer, Rust with the MSVC toolchain, Visual Studio Build Tools with **Desktop development with C++**, and WebView2. Use the [build commands](#build-commands).

## 简体中文

**仅适用于兼容的 Thermalright Vision 水冷散热器 LCD。** 应用通过 USB 控制 LCD 屏幕，不支持其他品牌的散热器，也不控制水泵或风扇。

已在 **Thermalright Mjolnir Vision** 上测试，屏幕分辨率为 **320×240**，USB ID 为 **87AD:70DB**。其他 Vision 型号请参阅[屏幕配置列表](src-tauri/src/device/catalog.rs)。仅凭 Thermalright 品牌无法确认兼容性。

### 安装与使用

1. 从 [Releases](https://github.com/hyena400/cooler-lcd-studio/releases) 下载便携版 `.exe` 或 Windows x64 安装程序。
2. 通过 USB 连接 LCD，完全退出 Thermalright TRCC，确保屏幕未被占用。
3. 打开 Cooler LCD Studio，选择背景并添加小组件。主题保存在本机。可在图层设置中启用覆盖整个小组件的底板并调整颜色和透明度。可在 **设置 → 界面语言** 中切换语言。

支持 Windows 10 和 11 x64。请从 GitHub Releases 下载安装程序，选择简体中文、英语或俄语，并联网完成安装。安装程序会准备 WebView2、FFmpeg 和 Python。若要读取 CPU 温度，请在 Windows 提示时允许安装 [Thermi 传感器服务](https://github.com/claudiopi/thermi)，并保留安装程序中的 PawnIO 选项。请登录相应客户端以自动读取 AI 额度。应用仅更新正在运行的客户端的额度。

主题和设置保存在 `%APPDATA%\com.thermalright.lcd.controller`。发行包中不包含个人主题、额度数据或登录凭据。当前 Windows 构建未进行数字签名。

### 从源代码构建

请安装 Node.js 20 或更高版本、使用 MSVC 工具链的 Rust、带有 **使用 C++ 的桌面开发** 工作负载的 Visual Studio Build Tools，以及 WebView2。请使用下方的[构建命令](#build-commands)。

## Build commands

```powershell
npm ci
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --no-bundle
npm run tauri build -- --bundles nsis
```

| Русский | English | 简体中文 | Path or command |
| --- | --- | --- | --- |
| Исполняемый файл | Desktop binary | 桌面程序 | `src-tauri/target/release/cooler-lcd-studio.exe` |
| Установщик | NSIS installer | NSIS 安装程序 | `src-tauri/target/release/bundle/nsis/` |
| Режим разработки | Desktop development | 桌面开发模式 | `npm run tauri dev` |
| Предпросмотр без USB | Browser preview without USB | 不连接 USB 的浏览器预览 | `npm run dev` |

## Лицензия / License / 许可证

Оригинальный открытый проект на Rust + Tauri v2 + React, без связи с Thermalright. Лицензия [GPL-3.0](LICENSE).

An original open-source Rust + Tauri v2 + React project, unaffiliated with Thermalright. Licensed under [GPL-3.0](LICENSE).

基于 Rust + Tauri v2 + React 构建的原创开源项目，与 Thermalright 无隶属关系。采用 [GPL-3.0](LICENSE) 许可证。
