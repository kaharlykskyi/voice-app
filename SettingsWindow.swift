// Вікно «Налаштування» — у тому ж графітовому стилі, що й «Історія». Ліворуч — п'ять розділів
// (обраний — бурштинова плашка), праворуч — обраний розділ:
//   Диктовка — ключ AssemblyAI (вставити, перевірити), мова диктовки, клавіша, словник;
//   Вигляд   — мова інтерфейсу, вигляд смужки;
//   Звуки    — усі набори звуків із падами (SoundsSection.swift), гучність; ↑↓ і пробіл;
//   Записи   — скільки займають, ліміт (найстаріші видаляються самі), видалити всі;
//   Система  — запуск разом із Маком, видалити Voice, версія.
// Esc або кнопка закриття — закрити.
import AppKit
import ServiceManagement
import SwiftUI

enum SettingsSection: String, CaseIterable, Identifiable {
    case dictation, look, sounds, records, system
    var id: String { rawValue }

    /// Українською — показується через T().
    var title: String {
        switch self {
        case .dictation: return "Диктовка"
        case .look: return "Вигляд"
        case .sounds: return "Звуки"
        case .records: return "Записи"
        case .system: return "Система"
        }
    }

    var icon: String {
        switch self {
        case .dictation: return "mic.fill"
        case .look: return "eye"
        case .sounds: return "speaker.wave.2.fill"
        case .records: return "waveform"
        case .system: return "gearshape"
        }
    }
}

/// Що сталося з ключем після «Зберегти».
enum KeyCheck: Equatable { case none, checking, works, rejected, unknown }

/// Кроки ліміту записів: 100, 200, … 1000 МБ і «Без обмежень» (0).
let audioLimitSteps = Array(stride(from: 100, through: 1000, by: 100)) + [0]

/// 300 → «300 МБ», 1000 → «1 ГБ», 0 → «Без обмежень».
func audioLimitTitle(_ mb: Int) -> String {
    if mb <= 0 { return T("Без обмежень") }
    if mb >= 1000 { return nb(T("{0} ГБ", mb % 1000 == 0 ? String(mb / 1000) : num1(Double(mb) / 1000))) }
    return nb(T("{0} МБ", mb))
}

final class SettingsModel: ObservableObject {
    @Published var section = SettingsSection.dictation
    @Published var keyTail: String?                 // останні 6 символів ключа; nil — ключа немає
    @Published var keyInput = ""
    @Published var keyCheck = KeyCheck.none
    @Published var language = Settings().language   // мова диктовки
    @Published var trigger = TriggerKey.byId(Settings().trigger)
    @Published var vocabularySize = 0
    @Published var uiLanguage = Settings().uiLanguage
    @Published var style = BarStyle(rawValue: Settings().style) ?? .wave
    @Published var audioBytes: Int64 = 0
    @Published var audioFiles = 0
    @Published var audioLimitMb = Settings().audioLimitMb
    @Published var login = SMAppService.Status.notRegistered
    let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

    var version: String { (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "1.2.0" }
}

struct SettingsActions {
    var saveKey: (String) -> Void = { _ in }
    var getKey: () -> Void = {}
    var setLanguage: (String) -> Void = { _ in }
    var setTrigger: (TriggerKey) -> Void = { _ in }
    var openVocabulary: () -> Void = {}
    var setUILanguage: (String) -> Void = { _ in }
    var setStyle: (BarStyle) -> Void = { _ in }
    var setAudioLimit: (Int) -> Void = { _ in }
    var deleteAudio: () -> Void = {}
    var setLaunchAtLogin: (Bool) -> Void = { _ in }
    var uninstall: () -> Void = {}
    var sectionShown: (SettingsSection) -> Void = { _ in }
}

// MARK: - Вигляд

struct SettingsView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var lab: SoundLab
    @ObservedObject private var l10n = L10n.shared
    var actions: SettingsActions
    var snapshot = false

    var body: some View {
        HStack(spacing: 0) {
            SettingsSidebar(model: model, select: select)
                .frame(width: 210)
                .frame(maxHeight: .infinity, alignment: .top)
                .background(Palette.smoke2.color.opacity(snapshot ? 1 : 0.86))
                .overlay(alignment: .trailing) { Rectangle().fill(Palette.paper.color.opacity(0.06)).frame(width: 1) }
            pane
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .id(l10n.lang)                                           // інша мова — перемалювати все
        .background(StudioBackdrop(solid: snapshot))
        .ignoresSafeArea(edges: .top)
        .frame(minWidth: 720, minHeight: 520)
        .environment(\.colorScheme, .dark)
    }

    private func select(_ s: SettingsSection) {
        guard s != model.section else { return }
        withAnimation(model.reduceMotion ? nil : .spring(response: 0.3, dampingFraction: 0.85)) { model.section = s }
        actions.sectionShown(s)
    }

    private var pane: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(T(model.section.title))
                .font(.system(size: 24, weight: .semibold, design: .serif))
                .foregroundColor(Palette.paper.color)
                .padding(.horizontal, 32)
                .padding(.top, 44)
                .padding(.bottom, 18)
            switch model.section {
            case .sounds:
                SoundsSection(lab: lab, snapshot: snapshot)
            case .system:
                scrolled { SystemSection(model: model, actions: actions) }
                Text(T("Voice {0}", model.version))
                    .font(.system(size: 11.5).monospacedDigit())
                    .foregroundColor(Palette.dim.color)
                    .padding(.horizontal, 32)
                    .padding(.bottom, 18)
            case .dictation:
                scrolled { DictationSection(model: model, actions: actions, snapshot: snapshot) }
            case .look:
                scrolled { LookSection(model: model, actions: actions) }
            case .records:
                scrolled { RecordsSection(model: model, actions: actions) }
            }
        }
        .id(model.section)
    }

    @ViewBuilder private func scrolled<C: View>(@ViewBuilder _ content: () -> C) -> some View {
        let body = content()
            .padding(.horizontal, 32)
            .padding(.bottom, 24)
            .frame(maxWidth: .infinity, alignment: .leading)
        if snapshot {
            body.frame(maxHeight: .infinity, alignment: .top)
        } else {
            ScrollView { body }
        }
    }
}

private struct SettingsSidebar: View {
    @ObservedObject var model: SettingsModel
    let select: (SettingsSection) -> Void
    @Namespace private var ns

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 7) {
                LogoMark().frame(width: 18, height: 18)
                Text("Voice").font(.system(size: 13, weight: .semibold)).foregroundColor(Palette.paper.color.opacity(0.85))
            }
            .padding(.horizontal, 6)
            Text(T("Налаштування"))
                .font(.system(size: 26, weight: .semibold, design: .serif))
                .foregroundColor(Palette.paper.color)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .padding(.horizontal, 6)
                .padding(.top, 10)
            VStack(spacing: 3) {
                ForEach(SettingsSection.allCases) { s in
                    SidebarItem(section: s, selected: model.section == s, ns: ns) { select(s) }
                }
            }
            .padding(.top, 22)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14)
        .padding(.top, 46)
    }
}

private struct SidebarItem: View {
    let section: SettingsSection
    let selected: Bool
    let ns: Namespace.ID
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: section.icon)
                    .font(.system(size: 12.5, weight: .semibold))
                    .frame(width: 18)
                Text(T(section.title))
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .foregroundColor(selected ? Palette.smoke.color : Palette.paper.color.opacity(hover ? 0.95 : 0.78))
            .padding(.horizontal, 12)
            .frame(height: 32)
            .background {
                if selected {
                    Capsule().fill(Palette.amber.color).matchedGeometryEffect(id: "section", in: ns)
                } else if hover {
                    Capsule().fill(Palette.paper.color.opacity(0.055))
                }
            }
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

// MARK: - Розділи

/// Найширше, що беруть перемикачі й кнопки-поля: ширше — розтягнуті й порожні.
private let controlWidth: CGFloat = 440

private struct DictationSection: View {
    @ObservedObject var model: SettingsModel
    let actions: SettingsActions
    let snapshot: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 22) {
            SettingBlock(title: T("Ключ AssemblyAI"), note: nil) {
                KeyEditor(model: model, actions: actions, snapshot: snapshot)
            }
            SettingBlock(title: T("Мова диктовки"), note: model.language == "uk"
                         ? T("Розпізнається після запису, за 2-4 с.")
                         : T("Текст з'являється одразу.")) {
                Segmented(options: UILang.allCases.map { SegOption(id: $0.rawValue, title: $0.name) },
                          selected: model.language, reduceMotion: model.reduceMotion) { actions.setLanguage($0) }
                    .frame(maxWidth: controlWidth)
            }
            SettingBlock(title: T("Клавіша для диктовки"), note: T("Двічі, щоб почати. Ще раз, щоб закінчити.")) {
                Segmented(options: TriggerKey.all.map { SegOption(id: $0.id, title: T($0.shortTitle)) },
                          selected: model.trigger.id, reduceMotion: model.reduceMotion) { actions.setTrigger(TriggerKey.byId($0)) }
                    .frame(maxWidth: controlWidth)
            }
            SettingBlock(title: T("Словник"), note: T("Слова, які треба писати саме так: API, Laravel.")) {
                let n = model.vocabularySize
                FieldButton(icon: "character.book.closed.fill", title: T("Відкрити словник"),
                            detail: n == 0 ? T("порожній") : numbered(n, "термін", "терміни", "термінів")) { actions.openVocabulary() }
                    .frame(maxWidth: controlWidth)
            }
        }
    }
}

/// Ключ AssemblyAI: який зараз, поле для нового, «Зберегти» (зберегти й перевірити) і відповідь перевірки.
private struct KeyEditor: View {
    @ObservedObject var model: SettingsModel
    let actions: SettingsActions
    let snapshot: Bool

    private var input: String { model.keyInput.components(separatedBy: .whitespacesAndNewlines).joined() }

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 7) {
                Image(systemName: "key.fill")
                    .font(.system(size: 11))
                    .foregroundColor(model.keyTail == nil ? Palette.signal.color : Palette.amber.color)
                Text(model.keyTail.map { T("Налаштовано · …{0}", $0) } ?? T("Не налаштовано"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundColor(model.keyTail == nil ? Palette.signal.color : Palette.paper.color.opacity(0.92))
                if model.keyTail == nil {
                    Text(T("Потрібен для розпізнавання. Безкоштовний."))
                        .font(.system(size: 11.5))
                        .foregroundColor(Palette.ash.color)
                        .lineLimit(1)
                        .padding(.leading, 4)
                }
            }
            HStack(spacing: 8) {
                KeyField(text: $model.keyInput, placeholder: T("Встав ключ (⌘V)"), snapshot: snapshot, onSubmit: save)
                    .frame(minWidth: 150)
                PrimaryButton(title: T("Зберегти"), key: nil, icon: "checkmark", height: 30) { save() }
                    .opacity(input.isEmpty ? 0.45 : 1)
                    .fixedSize()
                GhostButton(title: T("Отримати ключ"), icon: "arrow.up.right", height: 30) { actions.getKey() }
                    .fixedSize()
            }
            .frame(maxWidth: 560, alignment: .leading)
            result
        }
    }

    private func save() {
        let key = input
        guard !key.isEmpty, model.keyCheck != .checking else { return }
        actions.saveKey(key)
    }

    @ViewBuilder private var result: some View {
        switch model.keyCheck {
        case .none:
            EmptyView()
        case .checking:
            HStack(spacing: 7) {
                Spinner(size: 10, tint: Palette.amber)
                Text(T("Перевіряю…"))
            }
            .font(.system(size: 12))
            .foregroundColor(Palette.ash.color)
        case .works:
            line("checkmark.circle.fill", T("Ключ працює."), Palette.amber.color, Palette.paper.color.opacity(0.85))
        case .rejected:
            line("exclamationmark.triangle.fill", T("Ключ не підходить. Перевір і встав ще раз."),
                 Palette.signal.color, Palette.signal.color)
        case .unknown:
            line("wifi.slash", T("Немає зв'язку. Ключ перевіримо пізніше."), Palette.ash.color, Palette.ash.color)
        }
    }

    private func line(_ icon: String, _ text: String, _ iconColor: Color, _ textColor: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 7) {
            Image(systemName: icon).font(.system(size: 11, weight: .semibold)).foregroundColor(iconColor)
            Text(text).font(.system(size: 12, weight: .medium)).foregroundColor(textColor)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct LookSection: View {
    @ObservedObject var model: SettingsModel
    let actions: SettingsActions

    var body: some View {
        VStack(alignment: .leading, spacing: 22) {
            SettingBlock(title: T("Мова інтерфейсу"), note: nil) {
                Segmented(options: UILang.allCases.map { SegOption(id: $0.rawValue, title: $0.name) },
                          selected: model.uiLanguage, reduceMotion: model.reduceMotion) { actions.setUILanguage($0) }
                    .frame(maxWidth: controlWidth)
            }
            SettingBlock(title: T("Вигляд смужки"), note: T("Натисни, щоб побачити.")) {
                Segmented(options: BarStyle.allCases.map { SegOption(id: $0.rawValue, title: T($0.title)) },
                          selected: model.style.rawValue, reduceMotion: model.reduceMotion) { raw in
                    if let s = BarStyle(rawValue: raw) { actions.setStyle(s) }
                }
                .frame(maxWidth: controlWidth)
            }
        }
    }
}

private struct RecordsSection: View {
    @ObservedObject var model: SettingsModel
    let actions: SettingsActions

    private var stepIndex: Binding<Int> {
        Binding(get: {
            let mb = model.audioLimitMb
            if mb <= 0 { return audioLimitSteps.count - 1 }
            return min(audioLimitSteps.count - 2, max(0, Int((Double(mb) / 100).rounded()) - 1))
        }, set: { i in
            let mb = audioLimitSteps[min(audioLimitSteps.count - 1, max(0, i))]
            if mb != model.audioLimitMb { model.audioLimitMb = mb }
        })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 22) {
            Text(T("Зараз: {0}, {1}.", fileSize(model.audioBytes), numbered(model.audioFiles, "запис", "записи", "записів")))
                .font(.system(size: 13))
                .foregroundColor(Palette.paper.color.opacity(0.9))
                .fixedSize(horizontal: false, vertical: true)
            SettingBlock(title: T("Зберігати не більше"),
                         note: T("Старі записи видаляються самі. Текст лишається.")) {
                HStack(spacing: 16) {
                    StepSlider(index: stepIndex, count: audioLimitSteps.count) { actions.setAudioLimit(model.audioLimitMb) }
                        .frame(maxWidth: 300)
                    Text(audioLimitTitle(model.audioLimitMb))
                        .font(.system(size: 13, weight: .semibold).monospacedDigit())
                        .foregroundColor(Palette.paper.color.opacity(0.92))
                        .lineLimit(1)
                        .fixedSize()
                    Spacer(minLength: 0)
                }
                .frame(maxWidth: controlWidth)
            }
            DangerButton(title: T("Видалити всі записи"), icon: "trash", enabled: model.audioFiles > 0) { actions.deleteAudio() }
        }
    }
}

private struct SystemSection: View {
    @ObservedObject var model: SettingsModel
    let actions: SettingsActions

    var body: some View {
        VStack(alignment: .leading, spacing: 22) {
            SettingBlock(title: T("Запуск"), note: model.login == .requiresApproval
                         ? T("Увімкни Voice у System Settings → General → Login Items.") : nil) {
                Segmented(options: [SegOption(id: "on", title: T("Разом із Маком")), SegOption(id: "off", title: T("Вручну"))],
                          selected: model.login == .enabled || model.login == .requiresApproval ? "on" : "off",
                          reduceMotion: model.reduceMotion) { actions.setLaunchAtLogin($0 == "on") }
                    .frame(maxWidth: controlWidth)
            }
            SettingBlock(title: T("Видалити Voice"), note: nil) {
                FieldButton(icon: "trash", title: T("Видалити Voice з цього Мака"), detail: "", warn: true) { actions.uninstall() }
                    .frame(maxWidth: controlWidth)
            }
        }
    }
}

// MARK: - Спільні частини налаштувань

struct SettingBlock<Content: View>: View {
    let title: String
    let note: String?
    let content: Content

    init(title: String, note: String?, @ViewBuilder content: () -> Content) {
        self.title = title
        self.note = note
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.system(size: 12.5, weight: .semibold)).foregroundColor(Palette.paper.color.opacity(0.9))
            content
            if let note {
                Text(note)
                    .font(.system(size: 11.5))
                    .foregroundColor(Palette.ash.color)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: 480, alignment: .leading)
            }
        }
    }
}

struct SegOption: Identifiable {
    let id: String
    let title: String
}

/// Перемикач з кількох варіантів: бурштинова плашка перебігає під обраний.
struct Segmented: View {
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
                        .minimumScaleFactor(0.85)
                        .padding(.horizontal, 6)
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

struct FieldButton: View {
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
                    .lineLimit(1)
                Spacer(minLength: 6)
                Text(detail).font(.system(size: 11.5)).foregroundColor(Palette.ash.color).lineLimit(1)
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

/// Кнопка для того, що стирає: червонувата капсула.
struct DangerButton: View {
    let title: String
    let icon: String
    var enabled = true
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button { if enabled { action() } } label: {
            HStack(spacing: 7) {
                Image(systemName: icon).font(.system(size: 11.5, weight: .semibold))
                Text(title).font(.system(size: 12.5, weight: .medium))
            }
            .foregroundColor(Palette.signal.color.opacity(enabled ? (hover ? 1 : 0.92) : 0.4))
            .padding(.horizontal, 14)
            .frame(height: 30)
            .background(Capsule().fill(Palette.signal.color.opacity(enabled ? (hover ? 0.16 : 0.09) : 0.04)))
            .overlay(Capsule().strokeBorder(Palette.signal.color.opacity(enabled ? 0.3 : 0.12)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

/// Поле для ключа: крапки замість символів, ⌘V працює (HistoryWindow). У PNG — намальоване поле.
struct KeyField: View {
    @Binding var text: String
    let placeholder: String
    var snapshot = false
    var height: CGFloat = 30
    var onSubmit: () -> Void = {}
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 7) {
            Image(systemName: "key")
                .font(.system(size: 11, weight: .semibold))
                .foregroundColor(Palette.ash.color)
            if snapshot {
                Text(text.isEmpty ? placeholder : String(repeating: "•", count: min(text.count, 32)))
                    .font(.system(size: 13))
                    .foregroundColor(text.isEmpty ? Palette.ash.color.opacity(0.8) : Palette.paper.color)
                    .lineLimit(1)
                Spacer(minLength: 0)
            } else {
                SecureField("", text: $text, prompt: Text(placeholder).foregroundColor(Palette.ash.color.opacity(0.8)))
                    .textFieldStyle(.plain)
                    .font(.system(size: 13))
                    .foregroundColor(Palette.paper.color)
                    .focused($focused)
                    .onSubmit(onSubmit)
            }
        }
        .padding(.horizontal, 11)
        .frame(height: height)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Palette.smoke.color.opacity(0.7)))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous)
            .strokeBorder(focused ? Palette.amber.color.opacity(0.6) : Palette.paper.color.opacity(0.1)))
    }
}

/// Повзунок із кроками (власний — як WarmSlider, щоб малювався й у PNG).
struct StepSlider: View {
    @Binding var index: Int
    let count: Int
    var onEnd: () -> Void = {}

    var body: some View {
        GeometryReader { g in
            let w = max(1, g.size.width - 14)
            let frac = count > 1 ? CGFloat(index) / CGFloat(count - 1) : 0
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.paper.color.opacity(0.1)).frame(width: w, height: 4).offset(x: 7)
                ForEach(0..<max(count, 1), id: \.self) { i in
                    let x = count > 1 ? w * CGFloat(i) / CGFloat(count - 1) : 0
                    Capsule().fill(Palette.paper.color.opacity(i <= index ? 0 : 0.22))
                        .frame(width: 2, height: 6)
                        .offset(x: 7 + x - 1)
                }
                Capsule()
                    .fill(LinearGradient(colors: [Palette.ember.color, Palette.amber.color, Palette.filament.color],
                                         startPoint: .leading, endPoint: .trailing))
                    .frame(width: max(4, w * frac), height: 4)
                    .offset(x: 7)
                Circle()
                    .fill(Palette.paper.color)
                    .frame(width: 14, height: 14)
                    .shadow(color: .black.opacity(0.4), radius: 3, x: 0, y: 1)
                    .offset(x: w * frac)
            }
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { d in
                    guard count > 1 else { return }
                    let i = Int((clamp01(Double((d.location.x - 7) / w)) * Double(count - 1)).rounded())
                    if i != index { index = i }
                }
                .onEnded { _ in onEnd() })
        }
        .frame(height: 20)
    }
}

// MARK: - Вікно

final class SettingsWindowController: NSObject, NSWindowDelegate {
    private var window: NSWindow?
    private var monitor: Any?
    let model: SettingsModel
    private let lab: SoundLab
    private let actions: SettingsActions

    init(model: SettingsModel, lab: SoundLab, actions: SettingsActions) {
        self.model = model
        self.lab = lab
        self.actions = actions
        super.init()
    }

    var isOpen: Bool { window?.isVisible ?? false }
    var windowNumber: Int? { window?.windowNumber }

    func show(_ section: SettingsSection? = nil, activate: Bool = true) {
        if let s = section, s != model.section { model.section = s }
        if window == nil { build() }
        window?.title = T("Налаштування")
        if activate {
            NSApp.activate(ignoringOtherApps: true)
            window?.makeKeyAndOrderFront(nil)
        }
        window?.orderFrontRegardless()
    }

    func close() { window?.close() }

    /// Інша мова інтерфейсу — заголовок вікна теж (його видно в Mission Control).
    func retitle() { window?.title = T("Налаштування") }

    private func build() {
        let w = HistoryWindow(contentRect: NSRect(x: 0, y: 0, width: 780, height: 560),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        w.title = T("Налаштування")
        w.titlebarAppearsTransparent = true
        w.titleVisibility = .hidden
        w.isMovableByWindowBackground = true
        w.appearance = NSAppearance(named: .darkAqua)
        w.minSize = NSSize(width: 720, height: 520)
        w.isReleasedWhenClosed = false
        w.delegate = self
        let fx = NSVisualEffectView()
        fx.material = .hudWindow
        fx.blendingMode = .behindWindow
        fx.state = .active
        let h = NSHostingView(rootView: SettingsView(model: model, lab: lab, actions: actions))
        h.sizingOptions = [.minSize]
        h.translatesAutoresizingMaskIntoConstraints = false
        fx.addSubview(h)
        NSLayoutConstraint.activate([
            h.leadingAnchor.constraint(equalTo: fx.leadingAnchor),
            h.trailingAnchor.constraint(equalTo: fx.trailingAnchor),
            h.topAnchor.constraint(equalTo: fx.topAnchor),
            h.bottomAnchor.constraint(equalTo: fx.bottomAnchor),
        ])
        w.contentView = fx
        if !w.setFrameUsingName("VoiceSettings") { w.center() }
        w.setFrameAutosaveName("VoiceSettings")
        window = w
        // Розділ «Звуки»: ↑↓ — інший набір (одразу звучить), пробіл чи Return — послухати ще раз.
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            guard let self, let w = self.window, w.isKeyWindow, e.window === w, self.model.section == .sounds else { return e }
            guard e.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty else { return e }
            if (w.firstResponder as? NSTextView)?.isFieldEditor == true { return e }
            switch e.keyCode {
            case 125: self.lab.step(1); return nil                            // ↓
            case 126: self.lab.step(-1); return nil                           // ↑
            case 49, 36, 76: self.lab.choose(self.lab.selected); return nil   // пробіл, Return
            default: return e
            }
        }
    }
}
