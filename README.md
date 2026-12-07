# Voice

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

Mac-версія — Swift (тут, у корені; зібрати й поставити: `./install.sh`). Windows-версія — Rust ([windows/](windows/README.md)). Нова версія: `git tag vX.Y.Z && git push origin vX.Y.Z`, GitHub збирає обидва файли й викладає їх у Releases.
