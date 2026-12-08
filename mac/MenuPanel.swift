// Панель Voice під значком у смужці меню — замість стандартного сірого меню macOS.
// Угорі — стан і шестірня (відкриває вікно налаштувань); на сторінці «Статистика» — «‹ Назад» (і Esc). Є нова версія —
// бурштинова рамка «Оновити» (Updater.swift). Далі остання диктовка: текст книжковим шрифтом
// і кнопки «Копіювати» / «Вставити». Нижче — попередні диктовки (клік копіює), історія, статистика, підказка клавіш, вихід.
// Esc або клік деінде — закрити. Правий клік по значку — старе системне меню (про запас).
//
// Панель не активує Voice: програма, в якій ти друкуєш, лишається попереду, тож «Вставити» вставляє туди.
import AppKit
import SwiftUI

enum MenuPage {
    case main, stats
    var title: String {
        switch self {
        case .main: return "Voice"
        case .stats: return T("Статистика і баланс")
        }
    }
}

final class MenuModel: ObservableObject {
    @Published var phase = Phase.idle
    @Published var recStart = 0.0                  // monoNow() початку запису
    @Published var axTrusted = true
    @Published var micOK = true
    @Published var trigger = TriggerKey.byId(Settings().trigger)
    @Published var credit: CreditCheck?
    @Published var keyTail: String?                 // останні 6 символів ключа AssemblyAI; nil — ключа немає
    @Published var copiedId: String?
    @Published var page = MenuPage.main
    @Published var maxBody: CGFloat = 700           // найбільша висота сторінки (екран мінус шапка й низ)
    let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
}

struct MenuActions {
    var copy: (Entry) -> Void = { _ in }
    var paste: (Entry) -> Void = { _ in }
    var retry: (Entry) -> Void = { _ in }
    var openHistory: (Entry?) -> Void = { _ in }
    var openSettings: () -> Void = {}
    var openDashboard: () -> Void = {}
    var checkCredit: () -> Void = {}
    var openPermissions: () -> Void = {}
    var setKey: () -> Void = {}
    var getKey: () -> Void = {}
    var stop: () -> Void = {}
    var cancel: () -> Void = {}
    var update: () -> Void = {}                     // «Оновити», «Спробувати ще»
    var openReleasePage: () -> Void = {}            // «Що нового», «Завантажити вручну»
    var quit: () -> Void = {}
}

extension TriggerKey {
    /// Значок клавіші для підказок: ⇧ або ⌥.
    var glyph: String { family == .maskShift ? "⇧" : "⌥" }
    /// Українською — показується через T().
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
    @ObservedObject var update: UpdateModel
    @ObservedObject private var l10n = L10n.shared
    var actions: MenuActions
    var snapshot = false

    static let width: CGFloat = 360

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
            case .stats:
                FitScroll(maxHeight: model.maxBody, snapshot: snapshot) {
                    StatsPage(stats: UsageStats(store.entries, credit: model.credit), openDashboard: actions.openDashboard,
                              checkCredit: actions.checkCredit)
                }
                .transition(.opacity)
            }
            footer
        }
        .frame(width: Self.width)
        .id(l10n.lang)                                           // інша мова — перемалювати все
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
                IconButton(icon: "gearshape", help: T("Налаштування")) { actions.openSettings() }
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
            if update.release != nil { UpdateNotice(update: update, actions: actions) }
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
            Text(!model.axTrusted ? T("Немає дозволу «Універсальний доступ»") : T("Немає доступу до мікрофона"))
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(Palette.signal.color)
            Text(!model.axTrusted ? T("Дозволь його в налаштуваннях системи.") : T("Дозволь його в налаштуваннях системи."))
                .font(.system(size: 12))
                .foregroundColor(Palette.ash.color)
                .fixedSize(horizontal: false, vertical: true)
            GhostButton(title: T("Відкрити налаштування"), icon: "lock.open", height: 28) { actions.openPermissions() }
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
            Text(T("Немає ключа AssemblyAI"))
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(Palette.signal.color)
            Text(T("Без нього Voice не розпізнає голос."))
                .font(.system(size: 12))
                .foregroundColor(Palette.ash.color)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                PrimaryButton(title: T("Вставити ключ"), key: nil, icon: "key.fill", height: 28) { actions.setKey() }
                GhostButton(title: T("Отримати ключ"), icon: "arrow.up.right", height: 28) { actions.getKey() }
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
            PrimaryButton(title: T("Зупинити"), key: model.trigger.glyph, icon: "stop.fill", height: 30) { actions.stop() }
            GhostButton(title: T("Скасувати"), icon: "xmark", key: "Esc", height: 30) { actions.cancel() }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 14)
    }

    private var empty: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(T("Тут з'явиться остання диктовка"))
                .font(.system(size: 15, design: .serif))
                .foregroundColor(Palette.paper.color.opacity(0.92))
            Text(T("Двічі натисни {0} і говори.", T(model.trigger.title)))
                .font(.system(size: 12))
                .foregroundColor(Palette.ash.color)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 4)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 14)
    }

    private var summary: String {
        func takes(_ n: Int) -> String { numbered(n, "диктовка", "диктовки", "диктовок") }
        let withText = store.entries.filter { $0.hasText && $0.status != .discarded }
        let today = withText.filter { Calendar.current.isDateInToday($0.ts) }
        if !today.isEmpty {
            let w = today.reduce(0) { $0 + $1.words }
            return T("Сьогодні {0}, {1}", takes(today.count), wordsLabel(w))
        }
        return withText.isEmpty ? T("Диктовок ще немає") : T("Усього {0}", takes(withText.count))
    }

    // MARK: Низ

    private var footer: some View {
        let g = model.trigger.glyph
        return HStack(spacing: 6) {
            KeyCap(text: "\(g) \(g)")
            Text(T("почати"))
            KeyCap(text: g).padding(.leading, 6)
            Text(T("стоп"))
            KeyCap(text: "Esc").padding(.leading, 6)
            Text(T("скасувати"))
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

/// Є нова версія: бурштинова рамка, як у підказки про ключ (та червона). Далі — поступ, «Встановлюю…» чи збій.
private struct UpdateNotice: View {
    @ObservedObject var update: UpdateModel
    let actions: MenuActions

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            switch update.stage {
            case .none:
                Text(T("Є нова версія {0}", update.release?.version ?? ""))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundColor(Palette.amber.color)
                buttons {
                    PrimaryButton(title: T("Оновити"), key: nil, icon: "arrow.down", height: 28) { actions.update() }.fixedSize()
                    GhostButton(title: T("Що нового"), icon: "arrow.up.right", height: 28) { actions.openReleasePage() }.fixedSize()
                }
            case .downloading(let p):
                Text(T("Завантажую оновлення… {0}%", p))
                    .font(.system(size: 13, weight: .semibold).monospacedDigit())
                    .foregroundColor(Palette.paper.color.opacity(0.92))
                UpdateProgress(fraction: Double(p) / 100).padding(.top, 5)
            case .installing:
                HStack(spacing: 7) {
                    Spinner(size: 10, tint: Palette.amber)
                    Text(T("Встановлюю…"))
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(Palette.paper.color.opacity(0.92))
                }
            case .failed:
                Text(T("Не вдалося оновити."))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundColor(Palette.signal.color)
                buttons {
                    PrimaryButton(title: T("Спробувати ще"), key: nil, icon: "arrow.clockwise", height: 28) { actions.update() }
                        .fixedSize()
                    GhostButton(title: T("Завантажити вручну"), icon: "arrow.up.right", height: 28) { actions.openReleasePage() }
                        .fixedSize()
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.amber.color.opacity(0.08)))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Palette.amber.color.opacity(0.3)))
        .padding(.horizontal, 16)
        .padding(.bottom, 12)
    }

    /// Дві кнопки в рядок, а якщо довгі (російською) — одна під одною.
    private func buttons<C: View>(@ViewBuilder _ content: () -> C) -> some View {
        let c = content()
        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { c }
            VStack(alignment: .leading, spacing: 8) { c }
        }
        .padding(.top, 5)
    }
}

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
            Text(T("Потрібен дозвіл"))
        } else if needsKey && model.phase == .idle {
            Text(T("Немає ключа"))
        } else {
            switch model.phase {
            case .idle:
                Text(T("Готовий"))
            case .recording:
                if snapshot {
                    Text(T("Записую {0}", "0:07"))
                } else {
                    TimelineView(.periodic(from: .now, by: 0.5)) { _ in
                        Text(T("Записую {0}", clock(monoNow() - model.recStart)))
                    }
                }
            case .transcribing:
                Text(T("Розпізнаю…"))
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
                Text(e.appName ?? T("Невідома програма"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(Palette.ash.color)
                    .lineLimit(1)
                Spacer(minLength: 6)
                Text(e.hasText ? wordsLabel(e.words) : clock(e.audioS.rounded()))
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
                Text(failedLine(e))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundColor(Palette.signal.color)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 7)
                Text(e.hasAudio ? T("Запис збережено, можна спробувати ще.") : T("Запису вже немає."))
                    .font(.system(size: 12))
                    .foregroundColor(Palette.ash.color)
                    .padding(.top, 3)
            }
            HStack(spacing: 8) {
                if e.hasText {
                    PrimaryButton(title: copied ? T("Скопійовано") : T("Копіювати"), key: copied ? nil : "⌃⌥C",
                                  icon: copied ? "checkmark" : "doc.on.doc", height: 30) { actions.copy(e) }
                    GhostButton(title: T("Вставити"), icon: "character.cursor.ibeam", key: "⌃⌥V", height: 30) { actions.paste(e) }
                } else {
                    if e.hasAudio {
                        PrimaryButton(title: retrying ? T("Розпізнаю…") : T("Спробувати ще"), key: nil, icon: "arrow.clockwise",
                                      height: 30) { if !retrying { actions.retry(e) } }
                    }
                    GhostButton(title: T("В історії"), icon: "clock", height: 30) { actions.openHistory(e) }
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
                        Text(T("Скопійовано")).font(.system(size: 12.5, weight: .semibold))
                    }
                    .foregroundColor(Palette.amber.color)
                    .transition(.opacity)
                } else if e.hasText {
                    Text(oneLine(e.text))
                        .font(.system(size: 13.5, design: .serif))
                        .foregroundColor(Palette.paper.color.opacity(hover ? 0.97 : 0.8))
                        .lineLimit(1)
                } else {
                    Text(failedLine(e))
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
        .help(e.hasText ? T("Скопіювати") : T("Відкрити в історії"))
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
                    Text(T("Відкрити історію"))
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
    var title = T("Назад")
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
        .help(title)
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
        .help(T("Вийти з Voice"))
        .accessibilityLabel(T("Вийти з Voice"))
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
    private var panel: MenuPanel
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

    init(model: MenuModel, store: HistoryStore, ui: HistoryUI, actions: MenuActions, update: UpdateModel = UpdateModel()) {
        self.model = model
        panel = MenuPanelController.makePanel()
        let root = VStack(spacing: 0) {
            MenuView(model: model, store: store, ui: ui, update: update, actions: actions)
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

    private static func makePanel() -> MenuPanel {
        let p = MenuPanel(contentRect: NSRect(x: 0, y: 0, width: MenuView.width, height: 470),
                          styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        p.level = .popUpMenu
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = true
        p.hidesOnDeactivate = false
        p.isReleasedWhenClosed = false
        p.animationBehavior = .none
        p.becomesKeyOnlyIfNeeded = false
        p.isMovable = false
        p.appearance = NSAppearance(named: .darkAqua)
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        return p
    }

    /// Як і полоску (BarController.keepOnActiveSpace), macOS буває прив'язує панель до одного робочого столу:
    /// тоді клік по значку на іншому столі показав би її не там. Лікує лише нове вікно з тим самим вмістом.
    private func keepOnActiveSpace() {
        guard panel.windowNumber > 0, !panel.isOnActiveSpace, !panel.isVisible else { return }
        let old = panel
        old.onResign = nil
        old.contentView = nil
        panel = MenuPanelController.makePanel()
        panel.contentView = host
        panel.onResign = { [weak self] in self?.close() }
        log("меню: macOS прив'язала його до іншого робочого столу, створив вікно заново")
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
        keepOnActiveSpace()
        let a = anchor() ?? defaultAnchor()
        let screen = NSScreen.screens.first { $0.frame.intersects(a) } ?? NSScreen.main ?? NSScreen.screens.first
        let vf = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 875)
        model.maxBody = max(240, vf.height - 12 - 92 - 8)        // шапка 50 і низ 42
        anchorX = a.minX
        visible = vf
        let w = MenuView.width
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
