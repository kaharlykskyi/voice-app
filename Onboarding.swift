// Перший запуск без ключа AssemblyAI: вікно «Налаштуймо Voice» замість панелі. Без ключа Voice нічого не вміє,
// тож поки вікно відкрите, клавіші диктовки не працюють (смужка каже «Спершу встав ключ AssemblyAI»),
// а закрити вікно — означає вийти з Voice.
// Три кроки: зареєструватися, скопіювати ключ, вставити його сюди (з буфера — сам, якщо там ключ).
// «Перевірити й почати» перевіряє ключ в AssemblyAI; неперевіреного ключа тут не приймаємо.
import AppKit
import SwiftUI

final class OnboardingModel: ObservableObject {
    @Published var key = ""
    @Published var checking = false
    @Published var error: String?          // українською — показується через T()
    let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

    var cleanKey: String { key.components(separatedBy: .whitespacesAndNewlines).joined() }

    static let rejectedText = "Ключ не підходить. Перевір, чи скопійовано повністю."
    static let offlineText = "Немає зв'язку. Перевір інтернет."
}

struct OnboardingActions {
    var check: (String) -> Void = { _ in }
    var openSignup: () -> Void = {}
    var openKeys: () -> Void = {}
    var quit: () -> Void = {}
}

let assemblySignupURL = "https://www.assemblyai.com/dashboard/signup"
let assemblyKeysURL = "https://www.assemblyai.com/dashboard/api-keys"

struct OnboardingView: View {
    @ObservedObject var model: OnboardingModel
    @ObservedObject private var l10n = L10n.shared
    var actions: OnboardingActions
    var snapshot = false

    var body: some View {
        VStack(spacing: 0) {
            LogoMark().frame(width: 46, height: 46)
                .shadow(color: Palette.amber.color.opacity(0.35), radius: 14)
            Text(T("Налаштуймо Voice"))
                .font(.system(size: 28, weight: .semibold, design: .serif))
                .foregroundColor(Palette.paper.color)
                .padding(.top, 14)
            Text(T("Voice розпізнає голос через AssemblyAI. Потрібен безкоштовний ключ."))
                .font(.system(size: 13))
                .foregroundColor(Palette.ash.color)
                .multilineTextAlignment(.center)
                .lineSpacing(2)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 440)
                .padding(.top, 8)
            steps.padding(.top, 22)
            Spacer(minLength: 14)
            StartButton(title: model.checking ? T("Перевіряю…") : T("Перевірити й почати"), busy: model.checking,
                        enabled: !model.cleanKey.isEmpty && !model.checking) { submit() }
            Button(action: actions.quit) {
                Text(T("Вийти з Voice"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(Palette.ash.color)
                    .padding(.horizontal, 10)
                    .frame(height: 24)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.top, 8)
        }
        .padding(.horizontal, 28)
        .padding(.top, 40)
        .padding(.bottom, 20)
        .frame(width: 560, height: 520)
        .id(l10n.lang)
        .background(StudioBackdrop(solid: snapshot))
        .ignoresSafeArea(edges: .top)
        .environment(\.colorScheme, .dark)
    }

    private func submit() {
        let key = model.cleanKey
        guard !key.isEmpty, !model.checking else { return }
        actions.check(key)
    }

    private var steps: some View {
        VStack(alignment: .leading, spacing: 0) {
            StepRow(n: 1, title: T("Зареєструйся на AssemblyAI")) {
                GhostButton(title: T("Відкрити сайт"), icon: "arrow.up.right", height: 28, action: actions.openSignup)
                    .fixedSize()
            }
            divider
            StepRow(n: 2, title: T("Скопіюй ключ на сторінці API Keys")) {
                GhostButton(title: T("Відкрити API Keys"), icon: "arrow.up.right", height: 28, action: actions.openKeys)
                    .fixedSize()
            }
            divider
            VStack(alignment: .leading, spacing: 2) {
                StepRow(n: 3, title: T("Встав ключ сюди")) { EmptyView() }
                KeyField(text: $model.key, placeholder: T("Встав ключ (⌘V)"), snapshot: snapshot, height: 32, onSubmit: submit)
                    .padding(.leading, 32)
                if let e = model.error {
                    HStack(alignment: .firstTextBaseline, spacing: 7) {
                        Image(systemName: "exclamationmark.triangle.fill").font(.system(size: 11, weight: .semibold))
                        Text(T(e)).fixedSize(horizontal: false, vertical: true)
                    }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(Palette.signal.color)
                    .padding(.leading, 32)
                    .padding(.top, 8)
                }
            }
            .padding(.bottom, 8)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Palette.paper.color.opacity(0.04)))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Palette.paper.color.opacity(0.08)))
    }

    private var divider: some View {
        Rectangle().fill(Palette.paper.color.opacity(0.07)).frame(height: 1).padding(.leading, 32)
    }
}

private struct StepRow<Trailing: View>: View {
    let n: Int
    let title: String
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(spacing: 10) {
            Text("\(n)")
                .font(.system(size: 12, weight: .bold, design: .rounded))
                .foregroundColor(Palette.amber.color)
                .frame(width: 22, height: 22)
                .background(Circle().fill(Palette.amber.color.opacity(0.12)))
                .overlay(Circle().strokeBorder(Palette.amber.color.opacity(0.45)))
            Text(title)
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(Palette.paper.color.opacity(0.92))
                .fixedSize(horizontal: false, vertical: true)
                .layoutPriority(1)
            Spacer(minLength: 6)
            trailing
        }
        .padding(.vertical, 10)
    }
}

/// «Перевірити й почати»: велика бурштинова капсула; поки поле порожнє — притьмарена, поки перевіряє — зі спінером.
private struct StartButton: View {
    let title: String
    let busy: Bool
    let enabled: Bool
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button { if enabled { action() } } label: {
            HStack(spacing: 8) {
                if busy {
                    Spinner(size: 11, tint: Palette.smoke)
                } else {
                    Image(systemName: "checkmark").font(.system(size: 12, weight: .bold))
                }
                Text(title).font(.system(size: 13.5, weight: .semibold))
            }
            .foregroundColor(Palette.smoke.color)
            .padding(.horizontal, 22)
            .frame(minWidth: 240)
            .frame(height: 38)
            .background(Capsule().fill(LinearGradient(colors: [Palette.filament.color, Palette.amber.color],
                                                      startPoint: .top, endPoint: .bottom)))
            .shadow(color: Palette.amber.color.opacity(enabled && hover ? 0.5 : 0.25), radius: hover ? 12 : 8, x: 0, y: 3)
            .opacity(enabled || busy ? 1 : 0.45)
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

// MARK: - Вікно

final class OnboardingWindowController: NSObject, NSWindowDelegate {
    private var window: NSWindow?
    let model = OnboardingModel()
    private let actions: OnboardingActions
    private var finished = false
    /// Вікно закрили (не після вдалої перевірки) — вийти з Voice.
    var onCancel: () -> Void = {}

    init(actions: OnboardingActions) {
        self.actions = actions
        super.init()
    }

    var isOpen: Bool { window?.isVisible ?? false }

    func show() {
        if window == nil { build() }
        prefillFromClipboard()
        window?.title = T("Налаштуймо Voice")
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
        window?.orderFrontRegardless()
    }

    /// Ключ перевірено й збережено — закрити, не виходячи з Voice.
    func finish() {
        finished = true
        window?.close()
    }

    /// Якщо в буфері ключ AssemblyAI (32 шістнадцяткові символи) — одразу в поле.
    private func prefillFromClipboard() {
        guard model.key.isEmpty else { return }
        let clip = (NSPasteboard.general.string(forType: .string) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if looksLikeKey(clip) { model.key = clip }
    }

    private func build() {
        let w = HistoryWindow(contentRect: NSRect(x: 0, y: 0, width: 560, height: 520),
                              styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
        w.closesOnEscape = false                         // закрити = вийти з Voice; випадковий Esc не має цього робити
        w.title = T("Налаштуймо Voice")
        w.titlebarAppearsTransparent = true
        w.titleVisibility = .hidden
        w.isMovableByWindowBackground = true
        w.appearance = NSAppearance(named: .darkAqua)
        w.isReleasedWhenClosed = false
        w.delegate = self
        let fx = NSVisualEffectView()
        fx.material = .hudWindow
        fx.blendingMode = .behindWindow
        fx.state = .active
        let h = NSHostingView(rootView: OnboardingView(model: model, actions: actions))
        h.translatesAutoresizingMaskIntoConstraints = false
        fx.addSubview(h)
        NSLayoutConstraint.activate([
            h.leadingAnchor.constraint(equalTo: fx.leadingAnchor),
            h.trailingAnchor.constraint(equalTo: fx.trailingAnchor),
            h.topAnchor.constraint(equalTo: fx.topAnchor),
            h.bottomAnchor.constraint(equalTo: fx.bottomAnchor),
        ])
        w.contentView = fx
        w.setContentSize(NSSize(width: 560, height: 520))
        w.center()
        window = w
    }

    func windowWillClose(_ n: Notification) {
        if !finished { onCancel() }
    }
}
