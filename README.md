# Cooler LCD Studio

[Русский](#русский) · [English](#english) · [简体中文](#简体中文)

## Русский

**Только для совместимых экранов СЖО Thermalright Vision.** Приложение управляет LCD-экраном по USB. Оно не поддерживает СЖО других брендов и не управляет помпой или вентиляторами.

Проверено на **Thermalright Mjolnir Vision**, экран **320×240**, USB ID **87AD:70DB**. Для других моделей Vision сверьте профиль с [каталогом дисплеев](src-tauri/src/device/catalog.rs). Совпадение бренда само по себе не гарантирует совместимость.

### Установка и запуск

1. Скачайте портативный `.exe` или установщик Windows x64 в разделе [Releases](https://github.com/hyena400/cooler-lcd-studio/releases).
2. Подключите LCD по USB и полностью закройте Thermalright TRCC, чтобы он освободил экран.
3. Откройте Cooler LCD Studio, выберите фон и добавьте виджеты. Темы сохраняются локально. В настройках слоя можно включить подложку на весь виджет и выбрать её цвет и прозрачность. Язык меняется в **Настройках → Язык интерфейса**.

Поддерживаются Windows 10 и 11 x64 с WebView2. Изображения и GIF открываются сразу. Для видео нужен FFmpeg в `PATH`. Для температуры CPU можно использовать службу [Thermi](https://github.com/claudiopi/thermi), общую память HWiNFO или WMI LibreHardwareMonitor. Для автоматических AI-лимитов нужны Python 3 и соответствующие клиенты с активным входом в аккаунт. Лимиты обновляются только для запущенных клиентов.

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

Requires Windows 10 or 11 x64 with WebView2. Images and GIFs work out of the box. Video backgrounds require FFmpeg on `PATH`. CPU temperature can come from the [Thermi sensor service](https://github.com/claudiopi/thermi), HWiNFO shared memory, or LibreHardwareMonitor WMI. Automatic AI quotas require Python 3 and the appropriate signed-in clients. Quotas refresh only for clients that are running.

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

支持安装了 WebView2 的 Windows 10 和 11 x64。图片和 GIF 可直接使用。视频背景需要将 FFmpeg 添加到 `PATH`。CPU 温度可通过 [Thermi 传感器服务](https://github.com/claudiopi/thermi)、HWiNFO 共享内存或 LibreHardwareMonitor WMI 读取。自动读取 AI 额度需要 Python 3 和已登录的相应客户端，且只更新正在运行的客户端。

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

Независимый проект на базе [Vitral](https://github.com/Ntropicsam/vitral), без связи с Thermalright. Лицензия [GPL-3.0](LICENSE). FFmpeg, Thermi, PawnIO и AI-клиенты устанавливаются отдельно. Дополнительный прямой способ чтения Ryzen требует установленного PawnIO и подписанного модуля AMDFamily17 из [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules/releases) рядом с исполняемым файлом.

An independent project based on [Vitral](https://github.com/Ntropicsam/vitral), unaffiliated with Thermalright. Licensed under [GPL-3.0](LICENSE). FFmpeg, Thermi, PawnIO, and AI clients are installed separately. The optional direct Ryzen reader requires PawnIO and a signed AMDFamily17 module from [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules/releases) next to the executable.

本项目基于 [Vitral](https://github.com/Ntropicsam/vitral)，与 Thermalright 无隶属关系，采用 [GPL-3.0](LICENSE) 许可证。FFmpeg、Thermi、PawnIO 和 AI 客户端需要单独安装。可选的 Ryzen 直接读取功能需要安装 PawnIO，并将来自 [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules/releases) 的已签名 AMDFamily17 模块放在可执行文件旁。
