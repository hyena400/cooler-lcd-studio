# Cooler LCD Studio

A Windows editor and controller for compatible Thermalright Vision cooler displays. It sends themes, system telemetry, and AI quota widgets directly to the LCD over USB.

## Use it

1. Download **Cooler LCD Studio.exe** or the Windows setup file from the repository’s Releases page.
2. Connect a compatible LCD and quit Thermalright TRCC before opening Cooler LCD Studio so the display is available over USB.
3. Pick an image, GIF, or video, then add and arrange widgets in the preview. Theme changes are saved locally.

The app supports Windows 10 and 11 on x64 with WebView2. It was tested on a Thermalright Mjolnir Vision 320×240 with USB ID 87AD:70DB. Other Vision models using this controller may work. See the [display catalog](src-tauri/src/device/catalog.rs) for profiles.

### Optional features

| Feature | What it uses |
| --- | --- |
| Video backgrounds | FFmpeg on PATH. Images and GIFs work without FFmpeg. |
| CPU temperature | An available CPU temperature source. On Windows this includes the [Thermi sensor service](https://github.com/claudiopi/thermi), HWiNFO shared memory, or LibreHardwareMonitor WMI. With the Thermi system service installed, Cooler LCD Studio runs as a normal user. |
| Automatic AI quotas | Python 3 and the signed-in provider clients. ChatGPT uses Codex, Antigravity uses the running desktop session with the CLI as a fallback, and Claude uses the Claude Code usage cache. Widgets refresh only while the matching app is running and show data when the provider supplies it. |

Themes and application data are saved under `%APPDATA%\com.thermalright.lcd.controller`. The app keeps that directory name for compatibility with prior versions. The automatic quota worker writes `ai_quota.json` there. The repository and release do not include local themes, quota data, or credentials.

The interface is available in English, Russian, and Simplified Chinese.

## Build from source

Install Node.js 20 or newer, Rust with the MSVC toolchain, Visual Studio Build Tools with **Desktop development with C++**, and WebView2.

```powershell
npm ci
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --no-bundle
npm run tauri build -- --bundles nsis
```

The desktop binary is `src-tauri/target/release/cooler-lcd-studio.exe`. The NSIS installer is generated under `src-tauri/target/release/bundle/nsis/`. The initial Windows builds are unsigned.

For local development, use `npm run tauri dev`. Use `npm run dev` for the browser preview without USB access.

## Русский

Cooler LCD Studio — редактор тем и контроллер экранов СЖО Thermalright Vision. Он выводит на дисплей изображения, GIF, видео, системные датчики и остатки лимитов AI. Для обычного запуска права администратора не нужны. Для видео требуется FFmpeg, для автоматических AI-лимитов — Python 3 и клиент соответствующего сервиса. Температуру CPU на совместимых системах может отдавать служба Thermi.

Скачайте приложение в разделе Releases. Если экран занят, закройте TRCC и повторите запуск. Язык меняется в настройках.

## License and credits

Cooler LCD Studio is an independent project. It is not affiliated with Thermalright, OpenAI, Google, or Anthropic.

The project grew out of [Vitral](https://github.com/Ntropicsam/vitral), a GPL-3.0 Thermalright Vision controller by Ntropicsam and contributors. See [LICENSE](LICENSE). The release does not bundle FFmpeg, Thermi, PawnIO, or provider clients. The optional direct Ryzen reader can use a signed AMDFamily17 module obtained separately from [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules/releases) and placed next to the executable. It also requires an installed PawnIO driver and permission to access it.
