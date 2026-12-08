// Вікно «Налаштування» — у тому ж графітовому стилі, що й «Історія». Ліворуч — п'ять розділів
// (обраний — бурштинова плашка), праворуч — обраний розділ:
//   Диктовка — ключі AssemblyAI (список: основний і запасні, додати, змінити, видалити), мова диктовки, клавіша, словник;
//   Вигляд   — мова інтерфейсу, вигляд смужки, де вона з'являється (шість місць на маленькому екрані);
//   Звуки    — усі набори звуків із падами (SoundsSection.swift), гучність; ↑↓ і пробіл;
//   Записи   — скільки займають, ліміт (найстаріші видаляються самі), видалити всі;
//   Система  — запуск разом із Маком, оновлення (версія, перевірити, оновити), видалити Voice.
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

/// Що відомо про ключ з останньої перевірки (поки Voice працює).
enum KeyState: Equatable { case unknown, checking, works, rejected }

/// Рядок списку ключів: місце в keys.txt, останні 6 символів, стан.
struct KeyRow: Identifiable, Equatable {
    let index: Int
    let tail: String
    var state: KeyState
    var id: String { "\(index)-\(tail)" }
}

/// Що зараз відкрито в списку ключів: нічого, новий ключ, заміна ключа, «Видалити? Так / Ні».
enum KeyEdit: Equatable { case none, add, edit(Int), confirmDelete(Int) }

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
    @Published var keys: [KeyRow] = []              // у порядку keys.txt; перший — основний
    @Published var keyEdit = KeyEdit.none
    @Published var keyInput = ""
    @Published var keyOffline = false               // останню перевірку не вдалося зробити: немає зв'язку
    @Published var language = Settings().language   // мова диктовки
    @Published var trigger = TriggerKey.byId(Settings().trigger)
    @Published var vocabularySize = 0
    @Published var uiLanguage = Settings().uiLanguage
    @Published var style = BarStyle(rawValue: Settings().style) ?? .wave
    @Published var place = BarPlace(rawValue: Settings().barPosition) ?? .bottomCenter
    @Published var audioBytes: Int64 = 0
    @Published var audioFiles = 0
    @Published var audioLimitMb = Settings().audioLimitMb
    @Published var login = SMAppService.Status.notRegistered
    let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
}

struct SettingsActions {
    var saveKey: (String) -> Void = { _ in }          // у рядок, що відкритий (model.keyEdit): новий чи заміна
    var startKeyEdit: (KeyEdit) -> Void = { _ in }    // .add / .edit(i): відкрити поле (ключ із буфера — одразу в нього)
    var deleteKey: (Int) -> Void = { _ in }
    var getKey: () -> Void = {}
    var setLanguage: (String) -> Void = { _ in }
    var setTrigger: (TriggerKey) -> Void = { _ in }
    var openVocabulary: () -> Void = {}
    var setUILanguage: (String) -> Void = { _ in }
    var setStyle: (BarStyle) -> Void = { _ in }
    var setPlace: (BarPlace) -> Void = { _ in }
    var setAudioLimit: (Int) -> Void = { _ in }
    var deleteAudio: () -> Void = {}
    var setLaunchAtLogin: (Bool) -> Void = { _ in }
    var uninstall: () -> Void = {}
    var checkUpdates: () -> Void = {}
    var update: () -> Void = {}
    var openReleasePage: () -> Void = {}
    var sectionShown: (SettingsSection) -> Void = { _ in }
}

// MARK: - Вигляд

struct SettingsView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var lab: SoundLab
    @ObservedObject var update: UpdateModel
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
                scrolled { SystemSection(model: model, update: update, actions: actions) }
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
            SettingBlock(title: T("Ключі AssemblyAI"), note: model.keys.isEmpty
                         ? T("Потрібен для розпізнавання. Безкоштовний.")
                         : T("Якщо ключ не працює, Voice бере наступний.")) {
                KeysEditor(model: model, actions: actions, snapshot: snapshot)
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

/// Ключі AssemblyAI: рядок на ключ у порядку keys.txt (перший — основний, далі запасні), стан останньої перевірки,
/// «Змінити» й «Видалити»; під списком — «Додати ключ». Поле відкривається лише для нового ключа чи заміни;
/// ключів немає — поле одразу.
private struct KeysEditor: View {
    @ObservedObject var model: SettingsModel
    let actions: SettingsActions
    let snapshot: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(model.keys) { k in
                if model.keyEdit == .edit(k.index) {
                    KeyEditRow(model: model, actions: actions, snapshot: snapshot, cancellable: true)
                } else {
                    KeyRowView(row: k, canDelete: model.keys.count > 1, confirming: model.keyEdit == .confirmDelete(k.index),
                               edit: { actions.startKeyEdit(.edit(k.index)) },
                               askDelete: { model.keyEdit = .confirmDelete(k.index) },
                               delete: { actions.deleteKey(k.index) },
                               keep: { model.keyEdit = .none })
                        .frame(maxWidth: controlWidth)
                }
            }
            if model.keys.isEmpty {
                KeyEditRow(model: model, actions: actions, snapshot: snapshot, cancellable: false)
            } else if model.keyEdit == .add {
                KeyEditRow(model: model, actions: actions, snapshot: snapshot, cancellable: true)
            } else {
                GhostButton(title: T("Додати ключ"), icon: "plus", height: 26) { actions.startKeyEdit(.add) }
                    .fixedSize()
                    .padding(.top, 2)
            }
            if model.keyOffline {
                HStack(alignment: .firstTextBaseline, spacing: 7) {
                    Image(systemName: "wifi.slash").font(.system(size: 11, weight: .semibold))
                    Text(T("Немає зв'язку. Ключ перевіримо пізніше.")).font(.system(size: 12, weight: .medium))
                        .fixedSize(horizontal: false, vertical: true)
                }
                .foregroundColor(Palette.ash.color)
                .padding(.top, 2)
            }
        }
    }
}

/// Один ключ: …564e30, «основний»/«запасний», стан перевірки, олівець і кошик (або «Видалити? Так / Ні»).
private struct KeyRowView: View {
    let row: KeyRow
    let canDelete: Bool
    let confirming: Bool
    let edit: () -> Void
    let askDelete: () -> Void
    let delete: () -> Void
    let keep: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "key.fill")
                .font(.system(size: 11))
                .foregroundColor(row.state == .rejected ? Palette.signal.color : Palette.amber.color)
            Text("…" + row.tail)
                .font(.system(size: 12.5, weight: .medium, design: .monospaced))
                .foregroundColor(Palette.paper.color.opacity(0.92))
            Text(row.index == 0 ? T("основний") : T("запасний"))
                .font(.system(size: 10.5, weight: .semibold))
                .foregroundColor(Palette.ash.color)
                .padding(.horizontal, 7)
                .frame(height: 18)
                .background(Capsule().fill(Palette.paper.color.opacity(0.07)))
                .lineLimit(1)
                .fixedSize()
            if !confirming { status }
            Spacer(minLength: 6)
            if confirming {
                Text(T("Видалити?"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(Palette.signal.color)
                    .lineLimit(1)
                    .fixedSize()
                MiniButton(title: T("Так"), danger: true, action: delete)
                MiniButton(title: T("Ні"), action: keep)
            } else {
                RoundIconButton(icon: "pencil", help: T("Змінити"), action: edit)
                if canDelete { RoundIconButton(icon: "trash", help: T("Видалити"), action: askDelete) }
            }
        }
        .padding(.leading, 12)
        .padding(.trailing, 5)
        .frame(height: 32)
        .background(Capsule().fill(Palette.paper.color.opacity(0.05)))
        .overlay(Capsule().strokeBorder(confirming ? Palette.signal.color.opacity(0.35) : Palette.paper.color.opacity(0.08)))
    }

    @ViewBuilder private var status: some View {
        switch row.state {
        case .unknown:
            EmptyView()
        case .checking:
            Spinner(size: 9, tint: Palette.amber)
        case .works:
            mark("checkmark", T("працює"), Palette.amber)
        case .rejected:
            mark("xmark", T("не підходить"), Palette.signal)
        }
    }

    private func mark(_ icon: String, _ text: String, _ tint: RGB) -> some View {
        HStack(spacing: 4) {
            Image(systemName: icon).font(.system(size: 9.5, weight: .bold))
            Text(text).font(.system(size: 11.5, weight: .medium)).lineLimit(1)
        }
        .foregroundColor(tint.color)
        .fixedSize()
    }
}

/// Поле для нового ключа чи заміни (завширшки як рядки ключів), під ним «Зберегти», «Скасувати»
/// (якщо є куди повертатись), «Отримати ключ».
private struct KeyEditRow: View {
    @ObservedObject var model: SettingsModel
    let actions: SettingsActions
    let snapshot: Bool
    let cancellable: Bool

    private var input: String { model.keyInput.components(separatedBy: .whitespacesAndNewlines).joined() }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            KeyField(text: $model.keyInput, placeholder: T("Встав ключ (⌘V)"), snapshot: snapshot, onSubmit: save)
                .frame(maxWidth: controlWidth)
            HStack(spacing: 8) {
                PrimaryButton(title: T("Зберегти"), key: nil, icon: "checkmark", height: 28) { save() }
                    .opacity(input.isEmpty ? 0.45 : 1)
                    .fixedSize()
                if cancellable {
                    GhostButton(title: T("Скасувати"), icon: "xmark", height: 28) {
                        model.keyInput = ""
                        model.keyEdit = .none
                    }
                    .fixedSize()
                }
                LinkButton(title: T("Отримати ключ")) { actions.getKey() }
                    .fixedSize()
                    .padding(.leading, 4)
            }
        }
        .padding(.bottom, 2)
    }

    private func save() {
        let key = input
        guard !key.isEmpty else { return }
        actions.saveKey(key)
    }
}

/// Маленька кругла кнопка зі значком (олівець, кошик).
private struct RoundIconButton: View {
    let icon: String
    let help: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 11, weight: .semibold))
                .foregroundColor(Palette.paper.color.opacity(hover ? 0.95 : 0.6))
                .frame(width: 24, height: 24)
                .background(Circle().fill(Palette.paper.color.opacity(hover ? 0.1 : 0)))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(help)
        .accessibilityLabel(help)
    }
}

/// «Так» / «Ні» у рядку ключа.
private struct MiniButton: View {
    let title: String
    var danger = false
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundColor(danger ? Palette.signal.color : Palette.paper.color.opacity(hover ? 1 : 0.85))
                .lineLimit(1)
                .padding(.horizontal, 10)
                .frame(height: 22)
                .background(Capsule().fill((danger ? Palette.signal : Palette.paper).color.opacity(hover ? 0.16 : 0.08)))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .fixedSize()
    }
}

/// Посилання: текст і стрілка, без капсули.
private struct LinkButton: View {
    let title: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 3) {
                Text(title).font(.system(size: 12, weight: .medium)).lineLimit(1)
                Image(systemName: "arrow.up.right").font(.system(size: 9.5, weight: .bold))
            }
            .foregroundColor(hover ? Palette.filament.color : Palette.amber.color)
            .underline(hover)
            .frame(height: 28)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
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
            SettingBlock(title: T("Де з'являється смужка"), note: nil) {
                HStack(alignment: .center, spacing: 18) {
                    BarPlacePicker(selected: model.place, reduceMotion: model.reduceMotion) { actions.setPlace($0) }
                        .frame(width: 208, height: 130)
                    Text(T(model.place.title))
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(Palette.paper.color.opacity(0.92))
                        .lineLimit(1)
                        .fixedSize()
                }
            }
        }
    }
}

/// Де з'являється смужка: маленький екран зі смужкою меню вгорі й шістьма місцями (три вгорі, три внизу).
/// Обране — бурштинова капсула, під курсором — світліша.
private struct BarPlacePicker: View {
    let selected: BarPlace
    let reduceMotion: Bool
    let pick: (BarPlace) -> Void
    @State private var hover: BarPlace?

    private static let menuBar: CGFloat = 9

    var body: some View {
        let screen = RoundedRectangle(cornerRadius: 10, style: .continuous)
        VStack(spacing: 0) {
            Rectangle().fill(Palette.paper.color.opacity(0.07)).frame(height: Self.menuBar)
            VStack(spacing: 0) {
                row(Array(BarPlace.allCases.prefix(3)))
                row(Array(BarPlace.allCases.suffix(3)))
            }
        }
        .background(screen.fill(Palette.paper.color.opacity(0.035)))
        .clipShape(screen)
        .overlay(screen.strokeBorder(Palette.paper.color.opacity(0.1)))
    }

    private func row(_ places: [BarPlace]) -> some View {
        HStack(spacing: 0) { ForEach(places, id: \.self) { cell($0) } }
    }

    private func cell(_ p: BarPlace) -> some View {
        let on = p == selected
        let color = on ? Palette.amber.color : Palette.paper.color.opacity(hover == p ? 0.42 : 0.16)
        let align: Alignment
        switch (p.top, p.column) {
        case (true, -1): align = .topLeading
        case (true, 0): align = .top
        case (true, _): align = .topTrailing
        case (false, -1): align = .bottomLeading
        case (false, 0): align = .bottom
        case (false, _): align = .bottomTrailing
        }
        return Button {
            withAnimation(reduceMotion ? nil : .spring(response: 0.3, dampingFraction: 0.82)) { pick(p) }
        } label: {
            Capsule()
                .fill(color)
                .frame(width: 40, height: 9)
                .padding(10)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: align)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { h in hover = h ? p : (hover == p ? nil : hover) }
        .help(T(p.title))
        .accessibilityLabel(T(p.title))
        .accessibilityAddTraits(on ? .isSelected : [])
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
    @ObservedObject var update: UpdateModel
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
            SettingBlock(title: T("Оновлення"), note: nil) {
                UpdateBlock(update: update, actions: actions)
            }
            SettingBlock(title: T("Видалити Voice"), note: nil) {
                FieldButton(icon: "trash", title: T("Видалити Voice з цього Мака"), detail: "", warn: true) { actions.uninstall() }
                    .frame(maxWidth: controlWidth)
            }
        }
    }
}

/// «Оновлення»: версія, стан (найновіша / перевіряю / є нова / завантажую / встановлюю / не вдалося) і кнопки.
private struct UpdateBlock: View {
    @ObservedObject var update: UpdateModel
    let actions: SettingsActions

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            Text(T("Версія {0}", update.current))
                .font(.system(size: 12.5, weight: .medium).monospacedDigit())
                .foregroundColor(Palette.paper.color.opacity(0.92))
            status
            buttons
        }
    }

    @ViewBuilder private var status: some View {
        if let r = update.release {
            switch update.stage {
            case .none:
                line("arrow.down.circle.fill", T("Є нова версія {0}", r.version), Palette.amber.color, Palette.amber.color)
            case .downloading(let p):
                VStack(alignment: .leading, spacing: 7) {
                    Text(T("Завантажую оновлення… {0}%", p))
                        .font(.system(size: 12, weight: .medium).monospacedDigit())
                        .foregroundColor(Palette.paper.color.opacity(0.85))
                    UpdateProgress(fraction: Double(p) / 100).frame(maxWidth: 300)
                }
            case .installing:
                HStack(spacing: 7) {
                    Spinner(size: 10, tint: Palette.amber)
                    Text(T("Встановлюю…"))
                }
                .font(.system(size: 12, weight: .medium))
                .foregroundColor(Palette.paper.color.opacity(0.85))
            case .failed:
                line("exclamationmark.triangle.fill", T("Не вдалося оновити."), Palette.signal.color, Palette.signal.color)
            }
        } else if update.checking {
            HStack(spacing: 7) {
                Spinner(size: 10, tint: Palette.amber)
                Text(T("Перевіряю…"))
            }
            .font(.system(size: 12))
            .foregroundColor(Palette.ash.color)
        } else if update.latest {
            line("checkmark.circle.fill", T("Це найновіша версія."), Palette.amber.color, Palette.paper.color.opacity(0.85))
        }
    }

    /// Кнопки в рядок; не влазять (вузьке вікно, російська) — «Перевірити зараз» нижче.
    private var buttons: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                releaseButtons
                checkButton
            }
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) { releaseButtons }
                checkButton
            }
        }
    }

    @ViewBuilder private var releaseButtons: some View {
        if update.release != nil && update.stage == .none {
            PrimaryButton(title: T("Оновити"), key: nil, icon: "arrow.down", height: 30) { actions.update() }
                .fixedSize()
            GhostButton(title: T("Що нового"), icon: "arrow.up.right", height: 30) { actions.openReleasePage() }
                .fixedSize()
        } else if update.release != nil && update.stage == .failed {
            PrimaryButton(title: T("Спробувати ще"), key: nil, icon: "arrow.clockwise", height: 30) { actions.update() }
                .fixedSize()
            GhostButton(title: T("Завантажити вручну"), icon: "arrow.up.right", height: 30) { actions.openReleasePage() }
                .fixedSize()
        }
    }

    @ViewBuilder private var checkButton: some View {
        if !update.busy {
            GhostButton(title: T("Перевірити зараз"), icon: "arrow.triangle.2.circlepath", height: 30) {
                if !update.checking { actions.checkUpdates() }
            }
            .opacity(update.checking ? 0.45 : 1)
            .fixedSize()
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

/// Тонка смужка поступу (завантаження оновлення).
struct UpdateProgress: View {
    let fraction: Double

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.paper.color.opacity(0.1))
                Capsule()
                    .fill(LinearGradient(colors: [Palette.ember.color, Palette.amber.color, Palette.filament.color],
                                         startPoint: .leading, endPoint: .trailing))
                    .frame(width: max(3, g.size.width * clamp01(fraction)))
            }
        }
        .frame(height: 3)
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
    private let update: UpdateModel
    private let actions: SettingsActions

    init(model: SettingsModel, lab: SoundLab, actions: SettingsActions, update: UpdateModel = UpdateModel()) {
        self.model = model
        self.lab = lab
        self.update = update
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
        let h = NSHostingView(rootView: SettingsView(model: model, lab: lab, update: update, actions: actions))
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
