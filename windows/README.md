# Voice для Windows

Та сама диктовка, що й Voice для Mac, написана на Rust: двічі натискаєш **правий Alt** (або лівий Ctrl чи лівий Shift — у налаштуваннях), говориш, натискаєш його ще раз, і текст з'являється там, де стоїть курсор. Програма живе в треї біля годинника, пам'ятає всі диктовки й не губить запис, навіть якщо пропав інтернет.

Для користувачів: готовий встановлювач `Voice-Windows-Setup.exe` лежить у [Releases](https://github.com/kaharlykskyi/voice-app/releases). Нижче — для розробки.

## Як зроблено

| Тека | Що там |
|---|---|
| `core/` | логіка без прив'язки до системи: дані й формати (`history.jsonl`, `settings.json`, `keys.txt`, `dictionary.txt` — ті самі, що на Mac), AssemblyAI (Dictation під час запису, цілим файлом, запасний шлях через `/v2/transcript`), статистика |
| `bar/` | смужка внизу екрана: стан, анімація і малювання кадру в пікселях (tiny-skia) — три вигляди запису, «розпізнаю», «готово», повідомлення |
| `app/` | програма: трей, панель, вікна «Історія» і «Звуки» (egui), мікрофон (WASAPI через cpal), звуки, а в `app/src/platform/windows/` — перехоплення клавіш, вставка через буфер обміну, смужка поверх усіх вікон, автозапуск |
| `installer/` | встановлювач (Inno Setup) |

Частини, які не залежать від системи, перенесено зі Swift за допомогою [rust-anything](https://github.com/erkamyaman/rust-anything) і звірено з оригіналом на тисячах записаних випадків: формати й підрахунки (`Support.swift`), чистка тексту (`Dictation.swift`), захист від вигаданого на тиші й визначення голосу (`Silence.swift`), спектр для смужки (`Spectrum.swift`), словник (`Vocabulary.swift`). Ці порти лежать у `../rust/<одиниця>-rs/src/port.rs` і підключаються в `core/src/ported.rs` як є — той самий файл, що пройшов `rust-anything gate`.

Клавіші, мікрофон, вставка, вікна — це Windows API; їх звірити з Mac-версією неможливо, тож вони перевіряються руками на Windows.

## Зібрати

Потрібен Rust (stable). На Windows:

```
cd windows
cargo build --release -p voice          # target\release\voice.exe
cargo test -p voice-core
```

Встановлювач (потрібен Inno Setup 6): `iscc /DVersion=1.0.0 installer\voice.iss` → `dist\Voice-Windows-Setup.exe`.

На Mac можна перевіряти, що Windows-код компілюється (`cargo check -p voice --target x86_64-pc-windows-msvc`), запускати саму програму (без клавіш і вставки) і малювати екрани в PNG:

```
cargo run -p voice --example previews -- /tmp/voice-ui            # панель
cargo run -p voice --example previews_windows -- /tmp/voice-ui    # «Історія» і «Звуки»
cargo run -p voice-bar --example previews -- /tmp/voice-bar       # смужка
cargo run -p voice-core --example recognize -- запис.wav live     # розпізнати файл тим самим кодом
```

## Дані

`%APPDATA%\Voice\` — ключі, історія, налаштування, словник і звук диктовок (`audio\`), журнал `Voice.log` (без тексту диктовок і ключів). Звук старших за 14 днів диктовок видаляється, текст лишається. При видаленні програми дані лишаються.
