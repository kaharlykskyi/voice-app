# Voice

[![Остання версія](https://img.shields.io/github/v/release/kaharlykskyi/voice-app?label=%D0%B2%D0%B5%D1%80%D1%81%D1%96%D1%8F&color=ff9a3c)](https://github.com/kaharlykskyi/voice-app/releases/latest)
![macOS 13+](https://img.shields.io/badge/macOS-13%2B-1b1b1e?logo=apple)
![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-1b1b1e?logo=windows)
[![Ліцензія MIT](https://img.shields.io/badge/%D0%BB%D1%96%D1%86%D0%B5%D0%BD%D0%B7%D1%96%D1%8F-MIT-ff9a3c)](LICENSE)

Диктовка для Mac і Windows. Двічі натискаєш клавішу, говориш, натискаєш ще раз, і текст з'являється там, де стоїть курсор: у браузері, месенджері, терміналі, будь-де. Голос розпізнає сервіс AssemblyAI. Voice зберігає всі диктовки в історії й не губить запис, навіть якщо пропав інтернет.

## Що потрібно

- **Ключ AssemblyAI.** Безкоштовно: зареєструйся на [assemblyai.com](https://www.assemblyai.com/dashboard/signup) і скопіюй ключ на сторінці [API Keys](https://www.assemblyai.com/dashboard/api-keys). Новий акаунт отримує $50, цього вистачає на десятки годин диктовки. Voice попросить ключ під час встановлення (Windows) чи першого запуску (Mac) і перевірить, що він працює.
- **Mac:** macOS 13 або новіша. **Windows:** 10 або 11, 64 біти.

## Встановити

- **Mac:** завантаж [Voice-macOS.dmg](https://github.com/kaharlykskyi/voice-app/releases/latest/download/Voice-macOS.dmg), перетягни Voice у «Програми» й запусти. Першого разу macOS не відкриє непідписану програму: System Settings → Privacy & Security → **Open Anyway**. Потім дозволь Мікрофон і Універсальний доступ.
- **Windows:** завантаж [Voice-Windows-Setup.exe](https://github.com/kaharlykskyi/voice-app/releases/latest/download/Voice-Windows-Setup.exe) і запусти. Якщо Windows покаже «Windows захистила ваш комп'ютер»: **Докладніше** → **Усе одно запустити**. Voice з'явиться в треї біля годинника.

## Як користуватися

| | Mac | Windows |
|---|---|---|
| почати диктовку | двічі Option | двічі правий Alt |
| закінчити, текст вставиться під курсор | ще раз Option | ще раз правий Alt |
| скасувати запис | Esc | Esc |
| вставити / скопіювати останню диктовку | ⌃⌥V / ⌃⌥C | Ctrl+Alt+V / Ctrl+Alt+C |
| історія диктовок | ⌃⌥H | Ctrl+Alt+H |

У налаштуваннях (значок Voice → шестірня) можна змінити клавішу, мову диктовки й мову інтерфейсу (українська, English, русский), звуки, вигляд смужки й те, скільки місця можуть займати збережені записи.

## Для розробки

| Тека | Що там |
|---|---|
| [`mac/`](mac) | Mac-версія, Swift. Зібрати й поставити: `mac/install.sh` |
| [`windows/`](windows/README.md) | Windows-версія, Rust |
| [`shared/i18n/`](shared/i18n) | переклади інтерфейсу (українська, English, русский) для обох версій |
| [`shared/ported/`](shared/ported) | логіка, перенесена зі Swift на Rust за допомогою [rust-anything](https://github.com/erkamyaman/rust-anything) і звірена з оригіналом |

Нова версія: `git tag vX.Y.Z && git push origin vX.Y.Z`. GitHub збирає Windows-встановлювач і створює випуск; `.dmg` збирає `mac/release.sh vX.Y.Z` і додає `gh release upload vX.Y.Z mac/dist/Voice-macOS.dmg`.

## Ліцензія

Voice безкоштовний і відкритий, під ліцензією [MIT](LICENSE). Користуйся, змінюй і поширюй як хочеш, зокрема в комерційних проєктах. Єдина умова: збережи текст ліцензії. Програма надається «як є», без гарантій.
