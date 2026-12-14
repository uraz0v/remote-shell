# Remote Shell

Легковесный кроссплатформенный SSH, SFTP и RDP клиент на Rust (`egui` / `eframe`) для **macOS**, **Windows**, **Linux** и **Android**.

## Основные возможности

- **Вкладки и произвольные сплиты:**
  - Горизонтальное и вертикальное разделение окон (`SplitNode`), перетаскиваемые разделители, переключение вкладок по `Cmd+1..9` (macOS) / `Ctrl+1..9` (Windows/Linux) без сдвига на служебные панели.
  - Режим **Broadcast** (рассылка ввода во все или выбранные панели вкладки).
  - Сохранение и восстановление вкладок с историей терминала и точными временными метками строк и команд.
- **Быстрый SFTP прямо внутри SSH-сессии:**
  - Боковая панель файлов использует уже открытое SSH-соединение (без повторного входа).
  - Поддержка навигации, рекурсивной загрузки/скачивания папок, drag-and-drop и мультивыбора.
- **Встроенный RDP-клиент (`IronRDP` + `MS-RDPEGFX`):**
  - Встроенные сессии RDP во вкладках и сплитах, буфер обмена (`CLIPRDR`), динамический ресайз, проброс папок (`RDPDR`) и USB-устройств (на поддерживаемых ОС), режимы качества (`2.5K` / `4K` / `HiDPI`), а также запуск во внешнем клиенте.
- **Совместимость с сетевым оборудованием (Cisco ASA / Legacy SSH):**
  - Отдельный режим `cisco_mode` (`VT100`/`VT102`), **Paste Pacing** (регулируемая задержка вставки для консолей, чувствительных к переполнению буфера) и поддержка legacy KEX/шифров.
- **Интерактивное автодополнение команд:**
  - Локальная база команд с фильтрацией секретов, импортом из shell-истории, inline Ghost-подсказкой и всплывающим меню у курсора.
- **Сквозная зашифрованная синхронизация (`.rshell`):**
  - Шифрование `PBKDF2-HMAC-SHA256` (600 000 итераций) + `AES-256-GCM` с интерактивным окном **Diff & Merge**.
  - Транспорты: **Облака / Сетевые шары / Локальные файлы** (включая Android `SAF`), **SFTP**, **Приватный GitHub Gist** (с историей ревизий).
  - Авто-синхронизация с 4-уровневой защитой: self-check дешифровки в RAM, локальные снимки (`sync_backups/`), атомарная запись с ротацией `.bak1..3` и защита от перезаписи чужих изменений.

## Скачивание и установка

Готовые сборки для всех платформ доступны на странице [Releases](https://github.com/uraz0v/remote-shell/releases):

<!-- === START: [2026-12-14] Документация установки macOS .dmg и снятия карантина при первом запуске === -->
- **macOS (Apple Silicon):** `Remote-Shell-macos-arm64.dmg` (или `.zip`) — перенести `Remote Shell.app` в `/Applications`. При первом запуске без подписи Apple Developer ID разрешить открытие в *Системные настройки → Конфиденциальность и безопасность* или выполнить `xattr -cr "/Applications/Remote Shell.app"` (дальнейшие обновления из настроек проходят без предупреждений).
<!-- === END: [2026-12-14] Документация установки macOS .dmg и снятия карантина при первом запуске === -->
- **Windows (x64):** `Remote-Shell-windows-x86_64.exe` или `Remote-Shell-windows-x86_64.zip` — не требует внешних DLL (использует встроенный `WinCNG`).
- **Linux (Debian / Ubuntu):** `remote-shell_<version>_amd64.deb`:
  ```bash
  sudo apt install ./remote-shell_*.deb
  ```
- **Linux (RHEL / AlmaLinux / Rocky Linux 9 / Fedora):** `remote-shell-<version>-1.el9.x86_64.rpm`:
  ```bash
  sudo dnf install ./remote-shell-*.rpm
  ```
- **Linux (Portable):** `Remote-Shell-linux-x86_64.tar.gz`.
- **Android (arm64-v8a):** `Remote-Shell-arm64.apk`.

## Горячие клавиши по умолчанию

*(На macOS используется `Cmd`, на Windows/Linux — `Ctrl`; все комбинации можно переназначить в Настройках → Хоткеи.)*

| Действие | Сочетание |
| --- | --- |
| Быстрое подключение (Quick Connect) | `Cmd/Ctrl + E` |
| Новая локальная вкладка | `Cmd/Ctrl + T` |
| Переключение вкладок | `Cmd/Ctrl + 1..9` |
| Разделить панель вправо / вниз | `Cmd/Ctrl + D` / `Cmd/Ctrl + Shift + D` |
| Переключить фокус между панелями | `Cmd/Ctrl + ]` / `Cmd/Ctrl + [` |
| Закрыть панель / вкладку | `Cmd/Ctrl + W` |
| Панель SFTP | `Cmd/Ctrl + B` |
| Полноэкранный режим RDP | Настраивается в «Хоткеях» |

## Сборка из исходников

Требуется актуальный тулчейн Rust (`rustup`).

```bash
# Проверка и тесты
cargo test

# Сборка release-версии
cargo build --release
```

Скрипты упаковки по платформам:
<!-- === START: [2026-12-14] Скрипт сборки macOS .dmg === -->
- macOS `.app` и `.dmg`: `./scripts/bundle_macos.sh && ./scripts/package_macos_dmg.sh`
<!-- === END: [2026-12-14] Скрипт сборки macOS .dmg === -->
- Linux `.deb` и `.tar.gz`: `./scripts/package_linux_deb.sh`
- Linux `.rpm` (RHEL 9 / Fedora): `./scripts/package_linux_rpm.sh`
- Android `.apk` (`cargo-ndk` + Android SDK/NDK): `./scripts/build_android.sh`

## Лицензия

[MIT](https://opensource.org/licenses/MIT)
