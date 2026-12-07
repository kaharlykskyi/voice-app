// Панель Voice під значком у смужці меню — замість стандартного сірого меню macOS.
// Угорі — стан і шестірня налаштувань; на сторінках «Налаштування» і «Статистика» — «‹ Назад» (і Esc). Далі остання диктовка: текст книжковим шрифтом
// і кнопки «Копіювати» / «Вставити». Нижче — попередні диктовки (клік копіює), історія, статистика, підказка клавіш, вихід.
// Esc або клік деінде — закрити. Правий клік по значку — старе системне меню (про запас).
//
// Панель не активує Voice: програма, в якій ти друкуєш, лишається попереду, тож «Вставити» вставляє туди.
import AppKit
import ServiceManagement
import SwiftUI

enum MenuPage {
    case main, settings, stats
    var title: String {
        switch self {
        case .main: return "Voice"
        case .settings: return "Налаштування"
        case .stats: return "Статистика і баланс"
        }
    }
}

final class MenuModel: ObservableObject {
    @Published var phase = Phase.idle
    @Published var recStart = 0.0                  // monoNow() початку запису
    @Published var axTrusted = true
    @Published var micOK = true
    @Published var trigger = TriggerKey.byId(Settings().trigger)
    @Published var style = BarStyle(rawValue: Settings().style) ?? .wave
    @Published var soundTitle = ""
    @Published var login = SMAppService.Status.notRegistered   // автозапуск разом із Маком
    @Published var vocabularySize = 0
    @Published var credit: CreditCheck?
    @Published var keyTail: String?                 // останні 6 символів ключа AssemblyAI; nil — ключа немає
    @Published var language = Settings().language   // мова диктовки: "uk" | "ru"
    @Published var copiedId: String?
    @Published var page = MenuPage.main
    @Published var audioBytes: Int64 = 0            // скільки займає звук диктовок
    @Published var audioFiles = 0
    @Published var maxBody: CGFloat = 700           // найбільша висота сторінки (екран мінус шапка й низ)
    let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
}

struct MenuActions {
    var copy: (Entry) -> Void = { _ in }
    var paste: (Entry) -> Void = { _ in }
    var retry: (Entry) -> Void = { _ in }
    var openHistory: (Entry?) -> Void = { _ in }
    var setTrigger: (TriggerKey) -> Void = { _ in }
    var setLanguage: (String) -> Void = { _ in }
    var deleteAudio: () -> Void = {}
    var uninstall: () -> Void = {}
    var setStyle: (BarStyle) -> Void = { _ in }
    var openDashboard: () -> Void = {}
    var checkCredit: () -> Void = {}
    var setLaunchAtLogin: (Bool) -> Void = { _ in }
    var openVocabulary: () -> Void = {}
    var openSounds: () -> Void = {}
    var openPermissions: () -> Void = {}
    var setKey: () -> Void = {}
    var getKey: () -> Void = {}
    var stop: () -> Void = {}
    var cancel: () -> Void = {}
    var quit: () -> Void = {}
}

extension TriggerKey {
    /// Значок клавіші для підказок: ⇧ або ⌥.
    var glyph: String { family == .maskShift ? "⇧" : "⌥" }
    var shortTitle: String {
        switch id {
        case "rshift": return "Правий ⇧"
        case "ropt": return "Правий ⌥"
        default: return "Будь-який ⌥"
        }
    }
}

// MARK: - Вигляд

struct MenuView: View {
    @ObservedObject var model: MenuModel
    @ObservedObject var store: HistoryStore
    @ObservedObject var ui: HistoryUI
    var actions: MenuActions
    var snapshot = false

    static let width: CGFloat = 360
    /// Налаштування — ширші, у дві колонки (щоб не були вищі за екран).
    static let wideWidth: CGFloat = 660
    static func width(for page: MenuPage) -> CGFloat { page == .settings ? wideWidth : width }

    /// Що показує панель: розпізнані й нерозпізнані диктовки (без тиші, скасованих і тих, що ще йдуть).
    static func takes(_ entries: [Entry], limit: Int = 5) -> [Entry] {
        Array(entries.lazy.filter { e in
            switch e.status {
            case .pasted, .copied, .ready: return e.hasText
            case .failed: return true
            default: return false
            }
        }.prefix(limit))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            switch model.page {
            case .main: mainPage.transition(.opacity)
            case .settings: settingsPage.transition(.opacity)
            case .stats:
                FitScroll(maxHeight: model.maxBody, snapshot: snapshot) {
                    StatsPage(stats: UsageStats(store.entries, credit: model.credit), openDashboard: actions.openDashboard,
                              checkCredit: actions.checkCredit)
                }
                .transition(.opacity)
            }
            footer
        }
        .frame(width: Self.width(for: model.page))
        .background(MenuBackdrop())
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Palette.paper.color.opacity(0.1)))
        .environment(\.colorScheme, .dark)
    }

    private var needsPermission: Bool { !model.axTrusted || !model.micOK }
    private var needsKey: Bool { model.keyTail == nil }

    private func setPage(_ p: MenuPage) {
        withAnimation(model.reduceMotion ? nil : .easeOut(duration: 0.16)) { model.page = p }
    }

    // MARK: Шапка

    @ViewBuilder private var header: some View {
        if model.page == .main {
            HStack(spacing: 8) {
                LogoMark().frame(width: 20, height: 20)
                Text("Voice").font(.system(size: 13.5, weight: .semibold)).foregroundColor(Palette.paper.color)
                Spacer(minLength: 8)
                StatusChip(model: model, needsPermission: needsPermission, needsKey: needsKey, snapshot: snapshot)
                IconButton(icon: "gearshape", help: "Налаштування") { setPage(.settings) }
            }
            .padding(.leading, 16)
            .padding(.trailing, 10)
            .padding(.vertical, 12)
            .zIndex(1)
        } else {
            // Назва сторінки — посередині, «‹ Назад» — ліворуч, як у системних налаштуваннях.
            ZStack {
                Text(model.page.title)
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundColor(Palette.paper.color)
                HStack {
                    BackButton { setPage(.main) }
                    Spacer(minLength: 0)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 12)
            .zIndex(1)
        }
    }

    // MARK: Головна сторінка

    private var mainPage: some View {
        let list = Self.takes(store.entries)
        return VStack(alignment: .leading, spacing: 0) {
            if needsPermission { permission }
            if needsKey { keySetup }
            if model.phase == .recording { recordingControls }
            if let first = list.first {
                Featured(e: first, copied: model.copiedId == first.id,
                         retrying: ui.retrying.contains(first.id), actions: actions)
            } else {
                empty
            }
            if list.count > 1 {
                divider
                VStack(spacing: 0) {
                    ForEach(list.dropFirst()) { e in
                        OlderRow(e: e, copied: model.copiedId == e.id) {
                            if e.hasText { actions.copy(e) } else { actions.openHistory(e) }
                        }
                    }
                }
                .padding(.horizontal, 6)
                .padding(.vertical, 6)
            }
            divider
            VStack(spacing: 0) {
                HistoryRow(summary: summary) { actions.openHistory(nil) }
                StatsRow(stats: UsageStats(store.entries, credit: model.credit)) { setPage(.stats) }
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 6)
        }
    }

    private var permission: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(!model.axTrusted ? "Немає дозволу «Універсальний доступ»" : "Немає дозволу на мікрофон")
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(Palette.signal.color)
            Text(!model.axTrusted ? "Без нього Voice не чує клавіш і не вставляє текст." : "Без нього Voice не чує голосу.")
                .font(.system(size: 12))
                .foregroundColor(Palette.ash.color)
                .fixedSize(horizontal: false, vertical: true)
            GhostButton(title: "Відкрити налаштування дозволів", icon: "lock.open", height: 28) { actions.openPermissions() }
                .padding(.top, 5)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.signal.color.opacity(0.08)))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Palette.signal.color.opacity(0.25)))
        .padding(.horizontal, 16)
        .padding(.bottom, 12)
    }

    /// Ключа AssemblyAI немає — без нього нічого не розпізнається, тож кажемо про це одразу й прямо.
    private var keySetup: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text("Не налаштовано ключ AssemblyAI")
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(Palette.signal.color)
            Text("Голос розпізнає сервіс AssemblyAI. Ключ безкоштовний: на assemblyai.com → API Keys, там же $50 кредитів.")
                .font(.system(size: 12))
                .foregroundColor(Palette.ash.color)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                PrimaryButton(title: "Вставити ключ", key: nil, icon: "key.fill", height: 28) { actions.setKey() }
                GhostButton(title: "Отримати ключ", icon: "arrow.up.right", height: 28) { actions.getKey() }
            }
            .padding(.top, 5)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.signal.color.opacity(0.08)))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Palette.signal.color.opacity(0.25)))
        .padding(.horizontal, 16)
        .padding(.bottom, 12)
    }

    private var recordingControls: some View {
        HStack(spacing: 8) {
            PrimaryButton(title: "Зупинити", key: model.trigger.glyph, icon: "stop.fill", height: 30) { actions.stop() }
            GhostButton(title: "Скасувати", icon: "xmark", key: "Esc", height: 30) { actions.cancel() }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 14)
    }

    private var empty: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Тут з'явиться остання диктовка")
                .font(.system(size: 15, design: .serif))
                .foregroundColor(Palette.paper.color.opacity(0.92))
            Text("Двічі натисни \(model.trigger.title), говори, а тоді натисни його ще раз.")
                .font(.system(size: 12))
                .foregroundColor(Palette.ash.color)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 4)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 14)
    }

    private var summary: String {
        let nb = "\u{00A0}"                                         // число не відривається від слова
        func takes(_ n: Int) -> String { "\(n)\(nb)\(uaPlural(n, "диктовка", "диктовки", "диктовок"))" }
        let withText = store.entries.filter { $0.hasText && $0.status != .discarded }
        let today = withText.filter { Calendar.current.isDateInToday($0.ts) }
        if !today.isEmpty {
            let w = today.reduce(0) { $0 + $1.words }
            return "Сьогодні \(takes(today.count)), \(groupDigits(w))\(nb)\(uaPlural(w, "слово", "слова", "слів"))"
        }
        return withText.isEmpty ? "Тут збиратимуться всі диктовки" : "Усього \(takes(withText.count))"
    }

    // MARK: Налаштування

    private var settingsPage: some View {
        let col = (Self.wideWidth - 32 - 24) / 2
        return HStack(alignment: .top, spacing: 24) {
            VStack(alignment: .leading, spacing: 18) {
                SettingBlock(title: "Ключ AssemblyAI", note: model.keyTail == nil ? "Без ключа Voice не розпізнає голос." : nil) {
                    FieldButton(icon: "key.fill", title: model.keyTail.map { "Налаштовано · …\($0)" } ?? "Не налаштовано",
                                detail: model.keyTail == nil ? "Додати" : "Змінити", warn: model.keyTail == nil) { actions.setKey() }
                }
                SettingBlock(title: "Мова диктовки", note: model.language == "uk"
                             ? "Українську розпізнає звичайна модель AssemblyAI: текст з'явиться за 2–4 с після кінця запису."
                             : "Російську розпізнає модель для диктовки: текст з'являється майже одразу.") {
                    Segmented(options: [SegOption(id: "uk", title: "Українська"), SegOption(id: "ru", title: "Русский")],
                              selected: model.language, reduceMotion: model.reduceMotion) { id in
                        actions.setLanguage(id)
                    }
                }
                SettingBlock(title: "Словник", note: "Слова, які треба писати саме так: API, Shell, Laravel. Діє з наступної диктовки.") {
                    let n = model.vocabularySize
                    FieldButton(icon: "character.book.closed.fill", title: "Відкрити словник",
                                detail: n == 0 ? "порожній" : "\(n) \(uaPlural(n, "термін", "терміни", "термінів"))") { actions.openVocabulary() }
                }
                SettingBlock(title: "Клавіша для диктовки", note: "Двічі — почати, ще раз — зупинити.") {
                    Segmented(options: TriggerKey.all.map { SegOption(id: $0.id, title: $0.shortTitle) },
                              selected: model.trigger.id, reduceMotion: model.reduceMotion) { id in
                        actions.setTrigger(TriggerKey.byId(id))
                    }
                }
            }
            .frame(width: col, alignment: .leading)
            VStack(alignment: .leading, spacing: 18) {
                SettingBlock(title: "Вигляд смужки", note: "Натисни — і смужка покажеться внизу екрана.") {
                    Segmented(options: BarStyle.allCases.map { SegOption(id: $0.rawValue, title: $0.title) },
                              selected: model.style.rawValue, reduceMotion: model.reduceMotion) { raw in
                        if let s = BarStyle(rawValue: raw) { actions.setStyle(s) }
                    }
                }
                SettingBlock(title: "Звуки", note: nil) {
                    FieldButton(title: model.soundTitle.isEmpty ? "Обрати" : model.soundTitle,
                                detail: "Послухати всі") { actions.openSounds() }
                }
                SettingBlock(title: "Запуск", note: model.login == .requiresApproval
                             ? "Увімкни Voice у System Settings → General → Login Items." : nil) {
                    Segmented(options: [SegOption(id: "on", title: "Разом із Маком"), SegOption(id: "off", title: "Вручну")],
                              selected: model.login == .enabled || model.login == .requiresApproval ? "on" : "off",
                              reduceMotion: model.reduceMotion) { id in
                        actions.setLaunchAtLogin(id == "on")
                    }
                }
                SettingBlock(title: "Записи", note: "Звук диктовок зберігається, щоб їх можна було прослухати чи розпізнати ще раз. "
                             + "Старший за 14 днів видаляється сам; текст лишається в історії.") {
                    FieldButton(icon: "waveform",
                                title: model.audioFiles == 0 ? "Звук диктовок · порожньо" : "Звук диктовок · \(fileSize(model.audioBytes))",
                                detail: model.audioFiles == 0 ? "" : "Видалити") {
                        if model.audioFiles > 0 { actions.deleteAudio() }
                    }
                }
                SettingBlock(title: "Видалити Voice", note: nil) {
                    FieldButton(icon: "trash", title: "Видалити Voice з цього Мака", detail: "", warn: true) { actions.uninstall() }
                }
            }
            .frame(width: col, alignment: .leading)
        }
        .padding(.horizontal, 16)
        .padding(.top, 4)
        .padding(.bottom, 18)
    }

    // MARK: Низ

    private var footer: some View {
        let g = model.trigger.glyph
        return HStack(spacing: 6) {
            KeyCap(text: "\(g) \(g)")
            Text("почати")
            KeyCap(text: g).padding(.leading, 6)
            Text("стоп")
            KeyCap(text: "Esc").padding(.leading, 6)
            Text("скасувати")
            Spacer(minLength: 8)
            QuitButton { actions.quit() }
        }
        .font(.system(size: 11.5))
        .foregroundColor(Palette.ash.color)
        .padding(.leading, 16)
        .padding(.trailing, 10)
        .frame(height: 42)
        .overlay(alignment: .top) { Rectangle().fill(Palette.paper.color.opacity(0.07)).frame(height: 1) }
    }

    private var divider: some View {
        Rectangle().fill(Palette.paper.color.opacity(0.07)).frame(height: 1).padding(.horizontal, 16)
    }
}

// MARK: - Частини

/// Стан праворуч у шапці: «Готовий» / «Записую 0:07» / «Розпізнаю…» / «Потрібен дозвіл».
private struct StatusChip: View {
    @ObservedObject var model: MenuModel
    let needsPermission: Bool
    let needsKey: Bool
    let snapshot: Bool

    var body: some View {
        HStack(spacing: 6) {
            dot.frame(width: 10, height: 10)
            label
        }
        .font(.system(size: 12, weight: .medium).monospacedDigit())
        .foregroundColor(Palette.paper.color.opacity(0.8))
        .padding(.leading, 8)
        .padding(.trailing, 10)
        .frame(height: 24)
        .background(Capsule().fill(Palette.paper.color.opacity(0.055)))
    }

    @ViewBuilder private var dot: some View {
        if needsPermission || (needsKey && model.phase == .idle) {
            Circle().fill(Palette.signal.color).frame(width: 7, height: 7)
        } else {
            switch model.phase {
            case .idle:
                Circle().fill(Palette.amber.color).frame(width: 7, height: 7)
                    .shadow(color: Palette.amber.color.opacity(0.8), radius: 4)
            case .recording:
                PulseDot(tint: Palette.amber).scaleEffect(0.8)
            case .transcribing:
                Spinner(size: 9, tint: Palette.amber)
            }
        }
    }

    @ViewBuilder private var label: some View {
        if needsPermission {
            Text("Потрібен дозвіл")
        } else if needsKey && model.phase == .idle {
            Text("Немає ключа")
        } else {
            switch model.phase {
            case .idle:
                Text("Готовий")
            case .recording:
                if snapshot {
                    Text("Записую 0:07")
                } else {
                    TimelineView(.periodic(from: .now, by: 0.5)) { _ in
                        Text("Записую \(clock(monoNow() - model.recStart))")
                    }
                }
            case .transcribing:
                Text("Розпізнаю…")
            }
        }
    }
}

/// Остання диктовка: коли й де, текст, дії.
private struct Featured: View {
    let e: Entry
    let copied: Bool
    let retrying: Bool
    let actions: MenuActions

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Text(Fmt.time.string(from: e.ts))
                    .font(.system(size: 12, weight: .semibold).monospacedDigit())
                    .foregroundColor(Palette.filament.color)
                AppIconView(bundle: e.appBundle).frame(width: 14, height: 14).padding(.leading, 6)
                Text(e.appName ?? "Невідома програма")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(Palette.ash.color)
                    .lineLimit(1)
                Spacer(minLength: 6)
                Text(e.hasText ? wordsText(e.words) : clock(e.audioS.rounded()))
                    .font(.system(size: 11.5).monospacedDigit())
                    .foregroundColor(Palette.ash.color)
            }
            if e.hasText {
                Text(oneLine(e.text))
                    .font(.system(size: 15, design: .serif))
                    .foregroundColor(Palette.paper.color.opacity(0.95))
                    .lineSpacing(3)
                    .lineLimit(3)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 7)
            } else {
                Text("Не розпізналось: \((e.error ?? "невідома причина").lowercased())")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundColor(Palette.signal.color)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 7)
                Text(e.hasAudio ? "Запис збережено — можна розпізнати ще раз." : "Звуку цієї диктовки вже немає.")
                    .font(.system(size: 12))
                    .foregroundColor(Palette.ash.color)
                    .padding(.top, 3)
            }
            HStack(spacing: 8) {
                if e.hasText {
                    PrimaryButton(title: copied ? "Скопійовано" : "Копіювати", key: copied ? nil : "⌃⌥C",
                                  icon: copied ? "checkmark" : "doc.on.doc", height: 30) { actions.copy(e) }
                    GhostButton(title: "Вставити", icon: "character.cursor.ibeam", key: "⌃⌥V", height: 30) { actions.paste(e) }
                } else {
                    if e.hasAudio {
                        PrimaryButton(title: retrying ? "Розпізнаю…" : "Спробувати ще", key: nil, icon: "arrow.clockwise",
                                      height: 30) { if !retrying { actions.retry(e) } }
                    }
                    GhostButton(title: "В історії", icon: "clock", height: 30) { actions.openHistory(e) }
                }
                Spacer(minLength: 0)
            }
            .padding(.top, 13)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 14)
    }
}

/// Попередня диктовка одним рядком: час і початок тексту. Клік — скопіювати (нерозпізнана — відкрити в історії).
private struct OlderRow: View {
    let e: Entry
    let copied: Bool
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Text(Fmt.time.string(from: e.ts))
                    .font(.system(size: 11.5, weight: .medium).monospacedDigit())
                    .foregroundColor(Palette.ash.color)
                    .frame(width: 36, alignment: .leading)
                if copied {
                    HStack(spacing: 5) {
                        Image(systemName: "checkmark").font(.system(size: 11, weight: .bold))
                        Text("Скопійовано").font(.system(size: 12.5, weight: .semibold))
                    }
                    .foregroundColor(Palette.amber.color)
                    .transition(.opacity)
                } else if e.hasText {
                    Text(oneLine(e.text))
                        .font(.system(size: 13.5, design: .serif))
                        .foregroundColor(Palette.paper.color.opacity(hover ? 0.97 : 0.8))
                        .lineLimit(1)
                } else {
                    Text("Не розпізналось: \((e.error ?? "невідома причина").lowercased())")
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundColor(Palette.signal.color)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .frame(height: 30)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Palette.paper.color.opacity(hover ? 0.055 : 0)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(e.hasText ? "Скопіювати" : "Відкрити в історії")
    }
}

private struct HistoryRow: View {
    let summary: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Відкрити історію")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundColor(Palette.paper.color.opacity(hover ? 1 : 0.9))
                    Text(summary)
                        .font(.system(size: 11.5))
                        .foregroundColor(Palette.ash.color)
                        .lineLimit(1)
                }
                Spacer(minLength: 8)
                KeyCap(text: "⌃⌥H")
            }
            .padding(.horizontal, 10)
            .frame(height: 46)
            .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Palette.paper.color.opacity(hover ? 0.055 : 0)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

private struct SettingBlock<Content: View>: View {
    let title: String
    let note: String?
    let content: Content

    init(title: String, note: String?, @ViewBuilder content: () -> Content) {
        self.title = title
        self.note = note
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            Text(title).font(.system(size: 12.5, weight: .semibold)).foregroundColor(Palette.paper.color.opacity(0.9))
            content
            if let note {
                Text(note).font(.system(size: 11.5)).foregroundColor(Palette.ash.color)
            }
        }
    }
}

private struct SegOption: Identifiable {
    let id: String
    let title: String
}

/// Перемикач з кількох варіантів: бурштинова плашка перебігає під обраний.
private struct Segmented: View {
    let options: [SegOption]
    let selected: String
    let reduceMotion: Bool
    let pick: (String) -> Void
    @Namespace private var ns

    var body: some View {
        HStack(spacing: 2) {
            ForEach(options) { o in
                Button {
                    withAnimation(reduceMotion ? nil : .spring(response: 0.3, dampingFraction: 0.82)) { pick(o.id) }
                } label: {
                    Text(o.title)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundColor(o.id == selected ? Palette.smoke.color : Palette.paper.color.opacity(0.75))
                        .lineLimit(1)
                        .frame(maxWidth: .infinity)
                        .frame(height: 26)
                        .background {
                            if o.id == selected {
                                Capsule().fill(Palette.amber.color).matchedGeometryEffect(id: "seg", in: ns)
                            }
                        }
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(2)
        .background(Capsule().fill(Palette.paper.color.opacity(0.05)))
        .overlay(Capsule().strokeBorder(Palette.paper.color.opacity(0.08)))
    }
}

private struct FieldButton: View {
    var icon = "speaker.wave.2.fill"
    let title: String
    let detail: String
    var warn = false
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: icon).font(.system(size: 11)).foregroundColor(warn ? Palette.signal.color : Palette.amber.color)
                Text(title).font(.system(size: 12.5, weight: .medium))
                    .foregroundColor(warn ? Palette.signal.color : Palette.paper.color.opacity(0.92))
                Spacer(minLength: 6)
                Text(detail).font(.system(size: 11.5)).foregroundColor(Palette.ash.color)
                Image(systemName: "chevron.right").font(.system(size: 9.5, weight: .bold)).foregroundColor(Palette.ash.color)
            }
            .padding(.horizontal, 12)
            .frame(height: 30)
            .background(Capsule().fill(Palette.paper.color.opacity(hover ? 0.085 : 0.05)))
            .overlay(Capsule().strokeBorder(Palette.paper.color.opacity(0.08)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

private struct IconButton: View {
    let icon: String
    let help: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 13, weight: .medium))
                .foregroundColor(Palette.paper.color.opacity(hover ? 0.95 : 0.6))
                .frame(width: 26, height: 26)
                .background(Circle().fill(Palette.paper.color.opacity(hover ? 0.08 : 0)))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(help)
        .accessibilityLabel(help)
    }
}

/// «‹ Назад» — на попередню сторінку панелі (або з вікна — назад у панель).
struct BackButton: View {
    var title = "Назад"
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: "chevron.left").font(.system(size: 11, weight: .bold))
                Text(title).font(.system(size: 12.5, weight: .semibold))
            }
            .foregroundColor(Palette.paper.color.opacity(hover ? 1 : 0.85))
            .padding(.leading, 8)
            .padding(.trailing, 10)
            .frame(height: 26)
            .background(Capsule().fill(Palette.paper.color.opacity(hover ? 0.1 : 0.06)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help("Назад")
        .accessibilityLabel(title)
    }
}

private struct QuitButton: View {
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: "power")
                .font(.system(size: 12, weight: .semibold))
                .foregroundColor(hover ? Palette.signal.color : Palette.paper.color.opacity(0.55))
                .frame(width: 26, height: 26)
                .background(Circle().fill(Palette.paper.color.opacity(hover ? 0.07 : 0)))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help("Вийти з Voice")
        .accessibilityLabel("Вийти з Voice")
    }
}

/// Тло панелі: нейтральний графіт, як у вікнах, і ледь помітне зерно. Непрозоре —
/// щоб крізь панель не просвічував термінал.
private struct MenuBackdrop: View {
    var body: some View {
        Palette.smoke.color
            .overlay(Image(nsImage: Grain.image).resizable(resizingMode: .tile).opacity(0.03))
            .allowsHitTesting(false)
    }
}

/// 860 000 → «840 КБ», 124 000 000 → «118 МБ», 1,3 млрд → «1,2 ГБ» (двійкові одиниці, як у Windows-версії).
func fileSize(_ bytes: Int64) -> String {
    let b = Double(bytes), kb = 1024.0, mb = kb * 1024, gb = mb * 1024
    if b < mb { return "\(Int((b / kb).rounded(.up)))\u{00A0}КБ" }
    if b < gb { let v = b / mb; return v < 10 ? "\(ua1(v))\u{00A0}МБ" : "\(Int(v.rounded()))\u{00A0}МБ" }
    return "\(ua1(b / gb))\u{00A0}ГБ"
}

private struct PageHeightKey: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}

/// Сторінка, вища за екран, прокручується; шапка й низ панелі лишаються на місці.
private struct FitScroll<Content: View>: View {
    let maxHeight: CGFloat
    let snapshot: Bool
    @ViewBuilder let content: Content
    @State private var height: CGFloat = 0

    var body: some View {
        if snapshot {
            content
        } else {
            ScrollView(.vertical, showsIndicators: height > maxHeight) {
                content.background(GeometryReader { g in Color.clear.preference(key: PageHeightKey.self, value: g.size.height) })
            }
            .frame(height: max(1, min(height, maxHeight)))
            .onPreferenceChange(PageHeightKey.self) { height = $0 }
        }
    }
}

private func oneLine(_ s: String?) -> String {
    (s ?? "").replacingOccurrences(of: "\n", with: " ").trimmingCharacters(in: .whitespacesAndNewlines)
}

// MARK: - Панель на екрані

private struct MenuSizeKey: PreferenceKey {
    static var defaultValue: CGSize = .zero
    static func reduce(value: inout CGSize, nextValue: () -> CGSize) {
        let n = nextValue()
        value = CGSize(width: max(value.width, n.width), height: max(value.height, n.height))
    }
}

/// Панель стає ключовою (для Esc), але не активує Voice — програма під нею лишається попереду.
final class MenuPanel: NSPanel {
    var onResign: (() -> Void)?
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    override func resignKey() {
        super.resignKey()
        onResign?()
    }
}

final class MenuPanelController {
    let model: MenuModel
    private let panel: MenuPanel
    private var host: NSHostingView<AnyView>!
    private var mouseMonitor: Any?
    private var keyMonitor: Any?
    private var closeWork: DispatchWorkItem?
    private var gen = 0
    private var top: CGFloat = 0
    private var lastHeight: CGFloat = 470
    private var anchorX: CGFloat = 0
    private var visible = NSRect(x: 0, y: 0, width: 1440, height: 875)
    private(set) var isOpen = false
    private(set) var closedAt = -10.0
    /// Прямокутник значка в смужці меню (координати екрана).
    var anchor: () -> NSRect? = { nil }
    var onOpenChange: (Bool) -> Void = { _ in }

    init(model: MenuModel, store: HistoryStore, ui: HistoryUI, actions: MenuActions) {
        self.model = model
        panel = MenuPanel(contentRect: NSRect(x: 0, y: 0, width: MenuView.width, height: 470),
                          styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.level = .popUpMenu
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.animationBehavior = .none
        panel.becomesKeyOnlyIfNeeded = false
        panel.isMovable = false
        panel.appearance = NSAppearance(named: .darkAqua)
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        let root = VStack(spacing: 0) {
            MenuView(model: model, store: store, ui: ui, actions: actions)
                .fixedSize(horizontal: true, vertical: true)
                .background(GeometryReader { g in Color.clear.preference(key: MenuSizeKey.self, value: g.size) })
            Spacer(minLength: 0)
        }
        .onPreferenceChange(MenuSizeKey.self) { [weak self] size in
            DispatchQueue.main.async { self?.fit(size) }
        }
        host = NSHostingView(rootView: AnyView(root))
        host.sizingOptions = [.intrinsicContentSize]
        panel.contentView = host
        panel.onResign = { [weak self] in self?.close() }
    }

    var windowNumber: Int { panel.windowNumber }

    func toggle() {
        if isOpen { close(); return }
        if monoNow() - closedAt < 0.25 { return }          // щойно закрилась цим самим кліком
        open()
    }

    /// `makeKey: false` — лише показати (для перевірки вигляду), не забираючи клавіатуру.
    func open(makeKey: Bool = true) {
        closeWork?.cancel()
        closeWork = nil
        gen += 1
        let a = anchor() ?? defaultAnchor()
        let screen = NSScreen.screens.first { $0.frame.intersects(a) } ?? NSScreen.main ?? NSScreen.screens.first
        let vf = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 875)
        model.maxBody = max(240, vf.height - 12 - 92 - 8)        // шапка 50 і низ 42
        anchorX = a.minX
        visible = vf
        let w = MenuView.width(for: model.page)
        let fit = host.fittingSize.height
        let h = min(fit > 120 ? fit : lastHeight, vf.height - 12)
        top = min(a.minY, vf.maxY) - 6
        let x = max(vf.minX + 8, min(a.minX - 12, vf.maxX - w - 8))
        panel.setFrame(NSRect(x: x, y: top - h, width: w, height: h), display: true)
        panel.alphaValue = 0
        if makeKey { panel.makeKeyAndOrderFront(nil) } else { panel.orderFrontRegardless() }
        isOpen = true
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = model.reduceMotion ? 0 : 0.12
            panel.animator().alphaValue = 1
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in self?.panel.invalidateShadow() }
        if makeKey { installMonitors() }
        onOpenChange(true)
    }

    func close(animated: Bool = true) {
        closeWork?.cancel()
        closeWork = nil
        guard isOpen else { return }
        isOpen = false
        closedAt = monoNow()
        gen += 1
        let g = gen
        removeMonitors()
        onOpenChange(false)
        let finish = { [weak self] in
            guard let self, self.gen == g else { return }
            self.panel.orderOut(nil)
            self.model.page = .main
            self.model.copiedId = nil
        }
        if animated && !model.reduceMotion {
            NSAnimationContext.runAnimationGroup({ ctx in
                ctx.duration = 0.1
                self.panel.animator().alphaValue = 0
            }, completionHandler: finish)
        } else {
            finish()
        }
    }

    /// Закрити трохи згодом (щоб встигнути побачити «Скопійовано»).
    func closeSoon(_ t: Double) {
        closeWork?.cancel()
        let w = DispatchWorkItem { [weak self] in self?.close() }
        closeWork = w
        DispatchQueue.main.asyncAfter(deadline: .now() + t, execute: w)
    }

    /// Вміст змінив висоту — підігнати панель, тримаючи верхній край під смужкою меню.
    /// Вміст змінив розмір (інша сторінка) — підігнати панель, тримаючи верхній край під смужкою меню
    /// і не виходячи за край екрана.
    private func fit(_ size: CGSize) {
        let h = min(size.height, visible.height - 12), w = size.width
        guard h > 120, w > 100 else { return }
        lastHeight = h
        guard isOpen else { return }
        var f = panel.frame
        guard abs(f.height - h) > 0.5 || abs(f.width - w) > 0.5 else { return }
        f.origin.x = max(visible.minX + 8, min(anchorX - 12, visible.maxX - w - 8))
        f.origin.y = top - h
        f.size = CGSize(width: w, height: h)
        panel.setFrame(f, display: true)
        panel.invalidateShadow()
    }

    private func defaultAnchor() -> NSRect {
        let vf = (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 875)
        return NSRect(x: vf.maxX - 420, y: vf.maxY, width: 28, height: 24)
    }

    /// Клік у будь-якій іншій програмі (зокрема по чужому значку в смужці меню) — закрити; Esc — закрити.
    private func installMonitors() {
        removeMonitors()
        mouseMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]) { [weak self] _ in
            self?.close()
        }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            guard let self, self.isOpen, e.window === self.panel else { return e }
            if e.keyCode == 53 {                                                 // Esc: зі сторінки — назад, з головної — закрити
                if self.model.page != .main {
                    withAnimation(self.model.reduceMotion ? nil : .easeOut(duration: 0.16)) { self.model.page = .main }
                } else {
                    self.close()
                }
                return nil
            }
            return e
        }
    }

    private func removeMonitors() {
        if let m = mouseMonitor { NSEvent.removeMonitor(m) }
        if let m = keyMonitor { NSEvent.removeMonitor(m) }
        mouseMonitor = nil
        keyMonitor = nil
    }
}
