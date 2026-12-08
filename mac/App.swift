// Voice у смужці меню: клавіші, запис → AssemblyAI → вставка, історія, захист записів, звуки, налаштування.
//
// Захист записів: звук пишеться на диск із першої секунди; кожна диктовка одразу потрапляє в історію.
// Не розпізналось — запис лишається з кнопкою «Спробувати ще», а коли повернеться інтернет, Voice
// повторить сам. Впала програма посеред запису — при наступному запуску запис полагодиться і чекатиме в історії.
// Записи не ростуть без краю: понад ліміт (типово 300 МБ) найстаріші видаляються самі (AudioCleanup.swift).
// Без ключа AssemblyAI Voice на старті показує вікно першого ключа (Onboarding.swift) і нічого іншого не робить.
// Оновлення: Voice сам дивиться, чи є новіша версія, і ставить її на «Оновити» (Updater.swift).
import AppKit
import AVFoundation
import ApplicationServices
import Network
import ServiceManagement
import SwiftUI

let maxRecordingSeconds: Double = 600
let minRecordingSeconds: Double = 0.3
let warmEverySeconds: Double = 25
let autoRetryLimit = 3

enum Phase: String { case idle, recording, transcribing }

final class App: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private let noPrompts: Bool
    private let startedAt = Date()
    private var phase = Phase.idle
    private var axTrusted = false
    private var mic = "notDetermined"
    private var settings = Settings.load()
    private let keys = KeyWatcher()
    private let recorder = Recorder()
    private var sounds: Sounds!
    private let store = HistoryStore()
    private let historyUI = HistoryUI()
    private let playback = Playback()
    private var bar: BarController!
    private var history: HistoryWindowController!
    private var soundLab: SoundLab!
    private let settingsModel = SettingsModel()
    private var settingsWindow: SettingsWindowController!
    private var onboarding: OnboardingWindowController?
    private var item: NSStatusItem!
    private let menu = NSMenu()                      // старе системне меню — лише на правий клік, про запас
    private let menuModel = MenuModel()
    private var menuPanel: MenuPanelController!
    private var permTimer: Timer?
    private var recTimer: Timer?
    private var previewTimer: Timer?
    private var previewGen = 0              // новий показ смужки — попередній уже нічого не показує
    private var current: String?               // id диктовки, що записується або розпізнається
    private var live: LiveDictation?           // Dictation поточного запису: звук іде туди вже під час запису
    private var savedClipboard: [NSPasteboardItem]?   // що було в буфері до вставки; повертається після ⌘V
    private var clipboardRestore: DispatchWorkItem?
    private var recStartMono = 0.0
    private var lastWarm = 0.0
    private var lastGoodKey: String?
    private var lastStateKey = ""
    private var iconName = ""
    private var tapFailLogged = false
    private var pathMonitor: NWPathMonitor?
    private var online = true
    private let updateModel = UpdateModel()
    private var updater: Updater!
    private var keyStates: [String: KeyState] = [:]   // ключ → результат останньої перевірки (поки Voice працює)
    private var keyRecheck: Set<String> = []          // не перевірились (немає зв'язку) — ще раз, коли відкриють налаштування

    private var trigger: TriggerKey { TriggerKey.byId(settings.trigger) }

    init(noPrompts: Bool) {
        self.noPrompts = noPrompts
        super.init()
    }

    func applicationDidFinishLaunching(_ n: Notification) {
        for d in [dataDir, audioDir, home + "/Library/Logs"] {
            try? FileManager.default.createDirectory(atPath: d, withIntermediateDirectories: true)
        }
        L10n.shared.use(settings.uiLanguage)
        axTrusted = AXIsProcessTrusted()
        mic = micStatus()
        lastGoodKey = lastGoodKeyTail()
        log("старт: pid \(getpid())\(noPrompts ? " (--no-prompts)" : ""); універсальний доступ: \(axTrusted ? "так" : "ні"); мікрофон: \(mic); клавіша: \(trigger.title)")
        store.load()
        recoverInterrupted()
        autoCleanAudio()
        sounds = Sounds(set: SoundSet(rawValue: settings.soundSet) ?? .ticks, volume: settings.soundVolume)
        soundLab = SoundLab(selected: sounds.set, volume: settings.soundVolume)
        soundLab.audition = { [weak self] s, c in self?.sounds.audition(s, c) ?? 0 }
        soundLab.onChoose = { [weak self] s in self?.applySoundSet(s) }
        soundLab.onVolume = { [weak self] v in self?.sounds.volume = v }
        soundLab.onVolumeEnd = { [weak self] in
            guard let self else { return }
            self.settings.soundVolume = self.sounds.volume
            self.settings.save()
            if self.sounds.set != .off { self.soundLab.play(self.sounds.set, .start) }
        }
        settingsModel.audioLimitMb = settings.audioLimitMb
        updater = Updater(model: updateModel)
        updater.isIdle = { [weak self] in self?.phase == .idle }
        updater.installed = { [weak self] v in self?.restartIntoUpdate(v) }
        settingsWindow = SettingsWindowController(model: settingsModel, lab: soundLab, actions: settingsActions(), update: updateModel)
        bar = BarController()
        bar.model.style = BarStyle(rawValue: settings.style) ?? .wave
        bar.model.place = BarPlace(rawValue: settings.barPosition) ?? .bottomCenter
        history = HistoryWindowController(store: store, ui: historyUI, actions: historyActions(),
                                          triggerTitle: { [weak self] in self?.trigger.title ?? TriggerKey.anyOption.title })
        history.onClose = { [weak self] in self?.stopPlayback() }
        playback.onEnd = { [weak self] in self?.historyUI.playingId = nil }
        buildMenu()
        installEditMenu()
        keys.trigger = trigger
        keys.onAction = { [weak self] a in self?.handle(a) }
        recorder.onLevel = { [weak self] v, t, b in self?.gotLevel(v, t, b) }
        if !noPrompts {
            AVCaptureDevice.requestAccess(for: .audio) { [weak self] _ in
                DispatchQueue.main.async { self?.checkPermissions() }
            }
            _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
        }
        let t = Timer(timeInterval: 1, repeats: true) { [weak self] _ in self?.checkPermissions() }
        RunLoop.main.add(t, forMode: .common)
        permTimer = t
        checkPermissions()
        startNetworkMonitor()
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in self?.retryPending() }
        // ключа ще немає — без нього нічого не працює: вікно першого ключа
        if !noPrompts && loadKeys().isEmpty {
            log("ключа AssemblyAI немає — показую вікно першого ключа")
            showOnboarding()
        }
        announceUpdate()
        updater.start()
    }

    // MARK: - Оновлення

    /// Перший запуск після оновлення — «Оновлено до …» (раз).
    private func announceUpdate() {
        guard let from = takeUpdatedFrom(), compareVersions(from, updateModel.current) != 0 else { return }
        log("оновлено: \(from) → \(updateModel.current)")
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
            guard let self, self.phase == .idle else { return }
            self.bar.show(.message(icon: "checkmark", tint: .success, title: T("Оновлено до {0}", self.updateModel.current), detail: nil),
                          hideAfter: 3)
        }
    }

    /// Нова версія вже на місці (Voice вільний): запам'ятати, з якої оновились, запустити нову й вийти.
    private func restartIntoUpdate(_ version: String) {
        rememberUpdatedFrom(updateModel.current)
        log("оновлення: поставлено \(version), перезапускаю")
        relaunchWhenGone(Bundle.main.bundlePath)
        quit()
    }

    @objc private func updateFromMenu() { updater.install() }

    /// Головного меню не видно (програма живе в смужці меню), але без нього ⌘V/⌘C/⌘A не працюють
    /// у полях вводу — зокрема в полі ключа AssemblyAI.
    private func installEditMenu() {
        let main = NSMenu()
        let item = NSMenuItem()
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        item.submenu = edit
        main.addItem(item)
        NSApp.mainMenu = main
    }

    // MARK: - Дозволи і стан

    /// Раз на секунду. Перехоплювач клавіш ставимо лише з дозволом «Універсальний доступ».
    private func checkPermissions() {
        let ax = AXIsProcessTrusted(), m = micStatus()
        if ax != axTrusted { axTrusted = ax; log("універсальний доступ: \(ax ? "так" : "ні")") }
        if m != mic { mic = m; log("мікрофон: \(m)") }
        if ax && !keys.installed {
            if keys.install() {
                tapFailLogged = false
                log("клавіші увімкнено: двічі \(trigger.title) — почати, раз — зупинити, Esc — скасувати")
            } else if !tapFailLogged {
                tapFailLogged = true
                log("перехоплювач клавіш не встановився — чекаю дозволу")
            }
        } else if !ax && keys.installed {
            keys.remove()
            log("клавіші вимкнено — немає дозволу")
        }
        refresh()
    }

    private func refresh() {
        let name: String
        switch phase {
        case .idle: name = "mic"
        case .recording: name = "mic.fill"
        case .transcribing: name = "waveform"
        }
        if name != iconName {
            iconName = name
            let img = NSImage(systemSymbolName: name, accessibilityDescription: "Voice")
            img?.isTemplate = true
            item.button?.image = img
        }
        writeState()
        syncMenuModel()
    }

    /// Панель у смужці меню бачить стан через свою модель (оновлюємо лише те, що змінилось).
    private func syncMenuModel() {
        let m = menuModel
        if m.phase != phase { m.phase = phase }
        if m.recStart != recStartMono { m.recStart = recStartMono }
        if m.axTrusted != axTrusted { m.axTrusted = axTrusted }
        let micOK = mic == "authorized"
        if m.micOK != micOK { m.micOK = micOK }
        if m.trigger != trigger { m.trigger = trigger }
        if m.credit != settings.credit { m.credit = settings.credit }
        let keyList = loadKeys()
        let tail = keyList.first.map(keyTail)
        if m.keyTail != tail { m.keyTail = tail }
        let s = settingsModel
        let rows = keyRows(keyList)
        if s.keys != rows { s.keys = rows }
        switch s.keyEdit {
        case .edit(let i), .confirmDelete(let i): if i >= rows.count { s.keyEdit = .none }   // keys.txt змінили руками
        default: break
        }
        if s.trigger != trigger { s.trigger = trigger }
        if s.language != settings.language { s.language = settings.language }
        if s.uiLanguage != settings.uiLanguage { s.uiLanguage = settings.uiLanguage }
        if s.style != bar.model.style { s.style = bar.model.style }
        if s.place != bar.model.place { s.place = bar.model.place }
    }

    private func writeState() {
        let fields: [(String, String)] = [
            ("pid", jint(Int(getpid()))),
            ("started_at", jstr(iso(startedAt))),
            ("ax_trusted", jbool(axTrusted)),
            ("mic", jstr(mic)),
            ("hotkey_installed", jbool(keys.installed)),
            ("trigger", jstr(trigger.id)),
            ("state", jstr(phase.rawValue)),
        ]
        let key = fields.map { $0.1 }.joined(separator: "|")
        guard key != lastStateKey else { return }
        lastStateKey = key
        let text = jobj(fields + [("updated_at", jstr(iso(Date())))], pretty: true)
        try? Data(text.utf8).write(to: URL(fileURLWithPath: statePath), options: .atomic)
    }

    // MARK: - Клавіші

    private func handle(_ a: KeyAction) {
        // вікно першого ключа відкрите — без ключа нічого не працює
        if let o = onboarding, o.isOpen {
            if case .start = a {
                bar.show(.message(icon: "key.fill", tint: .warning, title: T("Спершу встав ключ AssemblyAI"), detail: nil), hideAfter: 2.5)
            }
            return
        }
        switch a {
        case .start: if phase == .idle { startRecording() }
        case .stop: if phase == .recording { stopRecording() }
        case .cancel: cancelRecording()
        case .pasteLast: pasteLast()
        case .copyLast: copyLast()
        case .history: history.toggle()
        }
    }

    // MARK: - Запис

    private func startRecording() {
        menuPanel.close(animated: false)            // клавіатура — назад програмі, куди піде текст
        mic = micStatus()
        guard mic == "authorized" else {
            log("запис не почато: мікрофон \(mic)")
            sounds.play(.error)
            bar.show(.message(icon: "mic.slash.fill", tint: .warning, title: T("Немає доступу до мікрофона"), detail: nil), hideAfter: 3)
            refresh()
            return
        }
        stopPreview()
        guard !loadKeys().isEmpty else {
            log("запис не почато: немає ключа AssemblyAI")
            sounds.play(.error)
            bar.show(.message(icon: "key.fill", tint: .warning, title: T("Немає ключа AssemblyAI"),
                              detail: T("встав його в налаштуваннях")), hideAfter: 3.5)
            refresh()
            return
        }
        let started = Date()
        var id = fileStamp.string(from: started)
        if store.entry(id) != nil { id += "-\(Int.random(in: 100...999))" }
        let file = audioDir + "/" + id + ".wav"
        sounds.play(.start)
        let keyList = loadKeys()
        // Dictation (звук на сервер уже під час запису) знає англійську й російську, але не українську —
        // українська йде файлом після «стоп»
        let streaming = !keyList.isEmpty && settings.language != "uk"
        let session = streaming ? LiveDictation(key: keyList[startIndex(keyList, lastGood: lastGoodKey)], language: settings.language) : nil
        recorder.setChunkSink(session.map { s in { s.feed($0) } })
        do {
            try recorder.start(file: file)
        } catch {
            recorder.setChunkSink(nil)
            session?.cancel()
            log("помилка мікрофона: \(error)")
            try? FileManager.default.removeItem(atPath: file)
            sounds.play(.error)
            bar.show(.message(icon: "mic.slash.fill", tint: .warning, title: T("Мікрофон не запустився"), detail: nil), hideAfter: 3)
            return
        }
        session?.start()
        live = session
        phase = .recording
        keys.setRecording(true)
        current = id
        recStartMono = monoNow()
        let front = NSWorkspace.shared.frontmostApplication
        var e = Entry(id: id, ts: started, status: .recording)
        e.audioFile = file
        e.costUsd = 0
        e.appName = front?.localizedName
        e.appBundle = front?.bundleIdentifier
        store.put(e)
        log("стан: recording")
        bar.beginRecording()
        bar.show(.recording)
        warmConnection()
        lastWarm = monoNow()
        let t = Timer(timeInterval: 0.25, repeats: true) { [weak self] _ in self?.recordingTick() }
        RunLoop.main.add(t, forMode: .common)
        recTimer = t
        refresh()
    }

    private func recordingTick() {
        guard phase == .recording else { return }
        if monoNow() - recStartMono >= maxRecordingSeconds {
            log("10 хвилин — зупиняю запис сам")
            stopRecording()
            return
        }
        if monoNow() - lastWarm >= warmEverySeconds {
            warmConnection()
            lastWarm = monoNow()
        }
    }

    private func gotLevel(_ rms: Float, _ t: Double, _ bands: [Float]) {
        guard phase == .recording else { return }
        bar.level(levelFromRMS(rms), at: t, bands: bands)
    }

    private func stopRecording() {
        guard phase == .recording, let id = current else { return }
        let t0 = monoNow()
        recTimer?.invalidate()
        recTimer = nil
        let samples = recorder.stop()
        let session = live
        live = nil
        keys.setRecording(false)
        let audioS = Double(samples.count) / Double(wavRate)
        guard audioS >= minRecordingSeconds else {
            session?.cancel()
            phase = .idle
            current = nil
            discard(id)
            sounds.play(.cancel)
            bar.hide()
            log("стан: idle — запис коротший за 0,3 с, відкинуто")
            refresh()
            return
        }
        // тиша (звук старту на початку не рахується) — не відправляємо, нічого не вставляємо
        let vad = VoiceActivity(samples: samples, ignoreFirst: chimeGuard)
        guard vad.voiced() >= 0.25 else {
            session?.cancel()
            phase = .idle
            current = nil
            store.update(id) { e in
                e.status = .empty
                e.audioS = audioS
                e.text = ""
                e.error = nil
            }
            sounds.play(.cancel)
            bar.show(.message(icon: "ear", tint: .neutral, title: T("Нічого не почув"), detail: nil), hideAfter: 1.6)
            log("стан: idle — тиша (\(ua1(audioS)) с запису, голосу \(ua1(vad.voiced())) с), не відправляю")
            autoCleanAudio()
            refresh()
            return
        }
        sounds.play(.stop)
        phase = .transcribing
        store.update(id) { $0.status = .transcribing; $0.audioS = audioS }
        log("стан: transcribing (\(ua1(audioS)) с звуку)")
        bar.show(.transcribing)
        refresh()
        recognize(makeWAV(samples), audioS: audioS, live: session) { [weak self] out in
            self?.finish(id: id, out: out, t0: t0, audioS: audioS, vad: vad)
        }
    }

    /// Dictation: те, що пішло під час запису, а якщо ні (довший за 2 хв, збій) — цілим файлом.
    /// Не вдалося й так — файлом через /v2/transcript, як було від початку (там і перебір ключів).
    private func recognize(_ wav: Data, audioS: Double, live: LiveDictation?, done: @escaping (Outcome) -> Void) {
        let keyList = loadKeys()
        let language = live?.language ?? settings.language
        guard !keyList.isEmpty, language != "uk" else { return runTranscription(wav, language: language, done: done) }
        let key = live?.key ?? keyList[startIndex(keyList, lastGood: lastGoodKey)]
        let got = { (text: String) in done(Outcome(text: tidyText(text), keyTail: keyTail(key), engine: .dictation)) }
        let whole = { [weak self] in
            dictate(wav, key: key, language: language, timeout: dictationDeadline(audioS)) { text, why in
                DispatchQueue.main.async {
                    if let text { return got(text) }
                    log("Dictation: \(why ?? "невідомо") — розпізнаю файлом")
                    self?.runTranscription(wav, language: language, done: done)
                }
            }
        }
        guard let live else { return whole() }
        live.finish(timeout: 6) { text, why in
            if let text { return got(text) }
            log("Dictation під час запису: \(why ?? "невідомо") — шлю цілим файлом")
            whole()
        }
    }

    /// Скільки секунд на початку запису займає звук старту (його мікрофон теж чує) — там голос не шукаємо.
    private var chimeGuard: Double {
        switch sounds.set {
        case .off: return 0
        case .ticks: return 0.2
        default: return 0.45
        }
    }

    private func runTranscription(_ wav: Data, language: String, done: @escaping (Outcome) -> Void) {
        let keyList = loadKeys()
        let start = startIndex(keyList, lastGood: lastGoodKey)
        Task.detached {
            let out = await transcribe(wav, keys: keyList, startAt: start, language: language, note: { log($0) })
            DispatchQueue.main.async { done(out) }
        }
    }

    @objc private func cancelRecording() {
        guard phase == .recording, let id = current else { return }
        recTimer?.invalidate()
        recTimer = nil
        let samples = recorder.stop()
        live?.cancel()
        live = nil
        keys.setRecording(false)
        phase = .idle
        current = nil
        let audioS = Double(samples.count) / Double(wavRate)
        let kept = audioS >= minRecordingSeconds
        if kept { store.update(id) { $0.status = .cancelled; $0.audioS = audioS } } else { discard(id) }
        sounds.play(.cancel)
        bar.show(.message(icon: "xmark", tint: .neutral, title: T("Скасовано"), detail: kept ? T("запис в історії") : nil), hideAfter: 1.1)
        log("стан: idle — запис скасовано")
        autoCleanAudio()
        refresh()
    }

    private func discard(_ id: String) {
        if let f = store.entry(id)?.audioFile { try? FileManager.default.removeItem(atPath: f) }
        store.update(id) { $0.status = .discarded; $0.audioFile = nil }
    }

    // MARK: - Результат

    private func finish(id: String, out: Outcome, t0: Double, audioS: Double, vad: VoiceActivity) {
        current = nil
        let total = ms(since: t0)
        let engine = out.engine
        // AssemblyAI рахує лише розпізнане
        let fileCost = out.text != nil ? engine.cost(audioS) : 0
        guard let raw = out.text else {
            let f = out.failure ?? .failed("невідомо")
            phase = .idle
            sounds.play(.error)
            bar.show(.message(icon: "exclamationmark.triangle.fill", tint: .warning, title: T(f.reason), detail: T("запис збережено")), hideAfter: 3.5)
            log("стан: idle — помилка: \(f.reason) (\(f.detail))")
            store.update(id) { e in
                e.status = .failed
                e.error = f.reason
                e.retryable = f.retryable
                e.totalMs = total
                e.keyTail = out.keyTail
                e.transcriptId = out.transcriptId
                e.engine = engine.rawValue
            }
            autoCleanAudio()
            refresh()
            return
        }
        if let k = out.keyTail { lastGoodKey = k }
        let cleaned = Hallucinations.clean(raw, words: out.words, vad: vad)
        if cleaned.removed > 0 { log("прибрано вигадане на тиші: \(cleaned.removed) слів") }
        let text = Vocabulary.load().apply(cleaned.text)
        if text.isEmpty {
            phase = .idle
            sounds.play(.cancel)
            bar.show(.message(icon: "ear", tint: .neutral, title: T("Нічого не почув"), detail: nil), hideAfter: 2)
            store.update(id) { e in
                e.status = .empty
                e.text = ""
                e.error = nil
                e.totalMs = total
                e.keyTail = out.keyTail
                e.transcriptId = out.transcriptId
                e.engine = engine.rawValue
                e.costUsd = (e.costUsd ?? 0) + fileCost
            }
            log("стан: idle — порожній текст (\(ua1(audioS)) с звуку, \(total) мс, \(engine.title))")
            autoCleanAudio()
            refresh()
            return
        }
        deliver(text) { [weak self] pasted in
            guard let self else { return }
            self.phase = .idle
            let front = NSWorkspace.shared.frontmostApplication
            if pasted {
                self.bar.show(.done(wordsLabel(wordCount(text))), hideAfter: 1.3)
            } else {
                self.bar.show(.message(icon: "doc.on.clipboard", tint: .accent, title: T("Текст у буфері"), detail: T("встав ⌘V")), hideAfter: 3)
            }
            self.store.update(id) { e in
                e.status = pasted ? .pasted : .copied
                e.text = text
                e.error = nil
                e.totalMs = total
                e.keyTail = out.keyTail
                e.transcriptId = out.transcriptId
                e.engine = engine.rawValue
                e.costUsd = (e.costUsd ?? 0) + fileCost
                if pasted, let f = front {
                    e.appName = f.localizedName ?? e.appName
                    e.appBundle = f.bundleIdentifier ?? e.appBundle
                }
            }
            log("стан: idle — \(pasted ? "вставлено" : "лише в буфері") (\(ua1(audioS)) с звуку, \(total) мс, \(engine.title), ключ …\(out.keyTail ?? "?"))")
            self.autoCleanAudio()
            self.refresh()
        }
    }

    /// Текст + пробіл у буфер, далі — ⌘V, щойно відпущено всі модифікатори. Вставилось — буфер за мить
    /// повертається до того, що там було; не вставилось — текст лишається в буфері, щоб вставити руками.
    private func deliver(_ text: String, done: @escaping (Bool) -> Void) {
        let pb = NSPasteboard.general
        // попередня вставка ще не повернула буфер: у ньому її текст, а справжній вміст уже збережено
        if clipboardRestore == nil { savedClipboard = clipboardSnapshot(pb) }
        clipboardRestore?.cancel()
        clipboardRestore = nil
        pb.clearContents()
        pb.setString(text + " ", forType: .string)
        let mine = pb.changeCount
        let done: (Bool) -> Void = { [weak self] pasted in
            if pasted { self?.restoreClipboard(ifStill: mine) } else { self?.savedClipboard = nil }
            done(pasted)
        }
        guard AXIsProcessTrusted() else { done(false); return }
        // відкрита панель Voice тримає клавіатуру — закрити й дати фокусу повернутися до програми під нею
        if menuPanel.isOpen { menuPanel.close(animated: false) }
        let wait = max(0, 0.15 - (monoNow() - menuPanel.closedAt))
        DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
            guard let self else { return }
            // попереду вікно самого Voice — вставляти нікуди, текст лишається в буфері
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == getpid() { done(false); return }
            self.whenModifiersReleased { released in
                guard released else { done(false); return }         // пальці досі на ⌃⌥⇧⌘ — не ризикуємо
                // окремий стан клавіш: фізично затиснуті модифікатори не домішуються до ⌘V
                let src = CGEventSource(stateID: .privateState)
                let down = CGEvent(keyboardEventSource: src, virtualKey: 9, keyDown: true)
                let up = CGEvent(keyboardEventSource: src, virtualKey: 9, keyDown: false)
                down?.flags = .maskCommand
                up?.flags = .maskCommand
                down?.post(tap: .cghidEventTap)
                up?.post(tap: .cghidEventTap)
                done(true)
            }
        }
    }

    private func clipboardSnapshot(_ pb: NSPasteboard) -> [NSPasteboardItem] {
        (pb.pasteboardItems ?? []).map { item in
            let copy = NSPasteboardItem()
            for t in item.types {
                if let d = item.data(forType: t) { copy.setData(d, forType: t) }
            }
            return copy
        }
    }

    /// Повернути старий вміст через секунду після ⌘V (раніше не можна: повільна програма читає буфер не одразу
    /// і вставила б старе) і лише якщо за цей час буфер ніхто не змінив.
    private func restoreClipboard(ifStill mine: Int) {
        let w = DispatchWorkItem { [weak self] in
            guard let self else { return }
            let items = self.savedClipboard
            self.savedClipboard = nil
            self.clipboardRestore = nil
            let pb = NSPasteboard.general
            guard let items, pb.changeCount == mine else { return }
            pb.clearContents()
            if !items.isEmpty { pb.writeObjects(items) }
        }
        clipboardRestore = w
        DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: w)
    }

    /// Чекає (до 2,5 с), поки відпущено ⌃⌥⇧⌘, щоб ⌘V не злився з пальцями на клавішах
    /// (з Control Terminal вставив би «екранований» текст — з \ перед кожним пробілом).
    private func whenModifiersReleased(waited: Double = 0, _ go: @escaping (Bool) -> Void) {
        let held = CGEventSource.flagsState(.combinedSessionState)
            .intersection([.maskControl, .maskAlternate, .maskCommand, .maskShift])
        if held.isEmpty {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { go(true) }
            return
        }
        if waited >= 2.5 { go(false); return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.03) { [weak self] in
            self?.whenModifiersReleased(waited: waited + 0.03, go)
        }
    }

    // MARK: - Останнє, копіювання

    private func pasteLast() {
        guard let text = store.lastWithText?.text else {
            if phase == .idle { bar.show(.message(icon: "tray", tint: .neutral, title: T("Історія ще порожня"), detail: nil), hideAfter: 1.5) }
            return
        }
        deliver(text) { [weak self] pasted in
            guard let self, !pasted, self.phase == .idle else { return }
            self.bar.show(.message(icon: "doc.on.clipboard", tint: .accent, title: T("Текст у буфері"), detail: T("встав ⌘V")), hideAfter: 2.5)
        }
    }

    private func copyLast() {
        guard let e = store.lastWithText else {
            if phase == .idle { bar.show(.message(icon: "tray", tint: .neutral, title: T("Історія ще порожня"), detail: nil), hideAfter: 1.5) }
            return
        }
        copy(e)
        if phase == .idle {
            bar.show(.message(icon: "checkmark", tint: .accent, title: T("Скопійовано"), detail: snippet(e.text, 26)), hideAfter: 1.5)
        }
    }

    private func copy(_ e: Entry) {
        guard let t = e.text, !t.isEmpty else { return }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(t, forType: .string)
        historyUI.flash(T("Скопійовано"))
    }

    // MARK: - Повтор невдалих

    private func retry(_ id: String, auto: Bool) {
        guard let e = store.entry(id), !e.busy, !historyUI.retrying.contains(id), let f = e.audioFile,
              let wav = FileManager.default.contents(atPath: f) else { return }
        historyUI.retrying.insert(id)
        store.update(id) { $0.attempts += 1 }
        log("повтор (\(auto ? "сам" : "вручну")): \(id)")
        let t0 = monoNow()
        let vad = VoiceActivity(wavFile: f, ignoreFirst: 0.45)
        recognize(wav, audioS: e.audioS, live: nil) { [weak self] out in
            guard let self else { return }
            self.historyUI.retrying.remove(id)
            guard let raw = out.text else {
                let fl = out.failure ?? .failed("невідомо")
                self.store.update(id) { e in
                    if e.status != .pasted && e.status != .copied && e.status != .ready {
                        e.status = .failed
                        e.error = fl.reason
                        e.retryable = fl.retryable
                    }
                }
                log("повтор не вдався: \(fl.reason) (\(fl.detail))")
                if !auto { self.sounds.play(.error) }
                self.autoCleanAudio()
                return
            }
            if let k = out.keyTail { self.lastGoodKey = k }
            let cleaned = Hallucinations.clean(raw, words: out.words, vad: vad)
            if cleaned.removed > 0 { log("прибрано вигадане на тиші: \(cleaned.removed) слів") }
            let text = Vocabulary.load().apply(cleaned.text)
            self.store.update(id) { e in
                if text.isEmpty {
                    if e.status != .pasted { e.status = .empty }
                } else if e.status != .pasted {
                    e.status = auto ? .ready : .copied
                }
                e.text = text
                e.error = nil
                e.retryable = false
                e.totalMs = ms(since: t0)
                e.keyTail = out.keyTail
                e.transcriptId = out.transcriptId
                e.engine = out.engine.rawValue
                e.costUsd = (e.costUsd ?? 0) + out.engine.cost(e.audioS)
            }
            log("повтор вдався: \(id) (\(text.isEmpty ? "тиша" : "\(wordCount(text)) слів"))")
            self.autoCleanAudio()
            guard !text.isEmpty, let fresh = self.store.entry(id) else { return }
            if !auto {
                self.copy(fresh)
            } else if self.phase == .idle {
                self.bar.show(.message(icon: "arrow.clockwise", tint: .success, title: T("Розпізнав збережений запис"),
                                       detail: T("він в історії")), hideAfter: 2.5)
            }
        }
    }

    /// Невдалі через зв'язок/сервер за останню добу — ще раз, сам (до 3 спроб).
    private func retryPending() {
        guard online else { return }
        let dayAgo = Date().addingTimeInterval(-86400)
        for e in store.entries where e.status == .failed && e.retryable && e.attempts < autoRetryLimit && e.ts > dayAgo {
            retry(e.id, auto: true)
        }
    }

    private func startNetworkMonitor() {
        let m = NWPathMonitor()
        m.pathUpdateHandler = { [weak self] p in
            let ok = p.status == .satisfied
            DispatchQueue.main.async {
                guard let self else { return }
                let was = self.online
                self.online = ok
                guard ok && !was else { return }
                log("інтернет повернувся — пробую невдалі записи")
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in self?.retryPending() }
            }
        }
        m.start(queue: DispatchQueue(label: "voice.net"))
        pathMonitor = m
    }

    // MARK: - Старт: полагодити обірване; ліміт записів

    private func recoverInterrupted() {
        for e in store.entries where e.busy {
            var secs = e.audioS
            if let f = e.audioFile, FileManager.default.fileExists(atPath: f) {
                if e.status == .recording { secs = repairWAV(f) ?? 0 }
            } else {
                secs = 0
            }
            if secs < minRecordingSeconds {
                discard(e.id)
                continue
            }
            let what = e.status == .recording ? "запису" : "розпізнавання"
            store.update(e.id) { x in
                x.status = .failed
                x.audioS = secs
                x.error = "Перервано: Voice закрився посеред \(what)"
                x.retryable = true
            }
            log("відновлено обірвану диктовку \(e.id) (\(ua1(secs)) с звуку)")
        }
    }

    /// Записи займають більше за ліміт — видалити найстаріші до 80 % ліміту (див. AudioCleanup.swift).
    /// Не чіпає диктовку, що записується, розпізнається, повторюється чи грає. Ліміт 0 — нічого не видаляє.
    private func autoCleanAudio() {
        guard settings.audioLimitMb > 0 else { return }
        let files = listAudioFiles()
        var keep = historyUI.retrying
        if let c = current { keep.insert(c) }
        if let p = historyUI.playingId { keep.insert(p) }
        let owners = store.entries.compactMap { e in
            e.audioFile.map { AudioOwner(id: e.id, file: ($0 as NSString).lastPathComponent, ts: e.ts,
                                         failed: e.status == .failed, busy: e.busy) }
        }
        let plan = audioCleanupPlan(files: files, owners: owners, keep: keep,
                                    limitBytes: Int64(settings.audioLimitMb) * 1_048_576)
        guard !plan.isEmpty else { return }
        let fm = FileManager.default
        var gone: Set<String> = []
        var freed: Int64 = 0
        for f in plan where (try? fm.removeItem(atPath: f.path)) != nil {
            gone.insert(f.name)
            freed += f.bytes
        }
        for e in store.entries {
            guard let f = e.audioFile, gone.contains((f as NSString).lastPathComponent) else { continue }
            store.update(e.id) { $0.audioFile = nil }
        }
        let mb = { (b: Int64) in ua1(Double(b) / 1_048_576) }
        log("автоочищення: видалено \(gone.count) записів (\(mb(freed)) МБ), лишилось \(mb(audioUsage(files).bytes - freed)) МБ")
        updateAudioUsage()
    }

    // MARK: - Вікно історії

    private func historyActions() -> HistoryActions {
        var a = HistoryActions()
        a.copy = { [weak self] e in self?.copy(e) }
        a.retry = { [weak self] e in self?.retry(e.id, auto: false) }
        a.play = { [weak self] e in self?.togglePlay(e) }
        a.seek = { [weak self] e, f in self?.seek(e, f) }
        a.reveal = { e in
            if let f = e.audioFile { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: f)]) }
        }
        a.back = { [weak self] in self?.backToPanel(from: { $0.history.close() }, page: .main) }
        a.progress = { [weak self] in self?.playback.progress ?? 0 }
        a.position = { [weak self] in self?.playback.position ?? 0 }
        return a
    }

    private func togglePlay(_ e: Entry) {
        if historyUI.playingId == e.id { stopPlayback(); return }
        guard let f = e.audioFile, playback.play(f) else { return }
        historyUI.playingId = e.id
    }

    /// Клік по хвилі: якщо цей запис уже грає — перемотати, інакше почати з цього місця.
    private func seek(_ e: Entry, _ fraction: Double) {
        if historyUI.playingId == e.id {
            playback.seek(fraction)
            return
        }
        guard let f = e.audioFile, playback.play(f, from: fraction) else { return }
        historyUI.playingId = e.id
    }

    private func stopPlayback() {
        playback.stop()
        historyUI.playingId = nil
    }

    // MARK: - Показ смужки (коли обираєш вигляд у меню)

    private func previewBar() {
        guard phase == .idle else { return }
        stopPreview()
        previewGen += 1
        let gen = previewGen
        bar.beginRecording()
        bar.show(.recording)
        let t0 = monoNow()
        let t = Timer(timeInterval: 1.0 / 47, repeats: true) { [weak self] _ in
            guard let self else { return }
            let now = monoNow(), s = now - t0
            if s < 2.6 {
                let f = SampleVoice.frame(at: s)
                self.bar.level(f.level, at: now, bands: f.bands)
            } else {
                self.stopPreview()
                self.bar.show(.transcribing)
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.9) { [weak self] in
                    guard let self, self.phase == .idle, self.previewGen == gen else { return }
                    self.bar.show(.done(wordsLabel(12)), hideAfter: 1.2)
                }
            }
        }
        RunLoop.main.add(t, forMode: .common)
        previewTimer = t
    }

    private func stopPreview() {
        previewTimer?.invalidate()
        previewTimer = nil
    }

    // MARK: - Панель у смужці меню

    private func buildMenu() {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        menu.autoenablesItems = false
        menu.delegate = self
        menuPanel = MenuPanelController(model: menuModel, store: store, ui: historyUI, actions: menuActions(), update: updateModel)
        menuPanel.anchor = { [weak self] in
            guard let b = self?.item.button, let w = b.window else { return nil }
            return w.convertToScreen(b.convert(b.bounds, to: nil))
        }
        menuPanel.onOpenChange = { [weak self] open in
            DispatchQueue.main.async { self?.item.button?.highlight(open) }
        }
        if let b = item.button {
            b.target = self
            b.action = #selector(statusClicked(_:))
            b.sendAction(on: [.leftMouseDown, .rightMouseDown])
        }
        rebuildMenu()
    }

    /// Клік по значку — панель Voice; правий клік (або з Control) — старе системне меню.
    @objc private func statusClicked(_ sender: Any?) {
        // без ключа нічого не працює — показати вікно першого ключа
        if let o = onboarding, o.isOpen { o.show(); return }
        let ev = NSApp.currentEvent
        if ev?.type == .rightMouseDown || ev?.modifierFlags.contains(.control) == true {
            menuPanel.close(animated: false)
            item.menu = menu
            item.button?.performClick(nil)
            item.menu = nil
            return
        }
        prepareMenuModel()
        menuPanel.toggle()
    }

    /// Свіже для панелі перед показом.
    private func prepareMenuModel() { syncMenuModel() }

    /// Скільки займають записи — у розділ «Записи» вікна налаштувань (лише коли воно відкрите).
    private func updateAudioUsage(force: Bool = false) {
        guard force || settingsWindow?.isOpen == true else { return }
        let u = audioUsage(listAudioFiles())
        if settingsModel.audioBytes != u.bytes { settingsModel.audioBytes = u.bytes }
        if settingsModel.audioFiles != u.files { settingsModel.audioFiles = u.files }
    }

    /// Видалити звук усіх диктовок, крім тієї, що саме записується чи розпізнається. Текст лишається в історії.
    private func deleteAudio() {
        menuPanel.close(animated: false)
        NSApp.activate(ignoringOtherApps: true)
        let u = audioUsage(listAudioFiles())
        guard u.files > 0 else { return }
        let a = NSAlert()
        a.alertStyle = .warning
        a.messageText = T("Видалити всі записи?")
        a.informativeText = T("Текст лишиться в історії.")
        a.addButton(withTitle: T("Видалити"))
        a.addButton(withTitle: T("Скасувати"))
        a.buttons.first?.hasDestructiveAction = true
        guard a.runModal() == .alertFirstButtonReturn else { return }
        let busy = Set(store.entries.filter { $0.busy }.compactMap { $0.audioFile })
        let fm = FileManager.default
        var bytes: Int64 = 0, files = 0
        for n in (try? fm.contentsOfDirectory(atPath: audioDir)) ?? [] {
            let p = audioDir + "/" + n
            guard !busy.contains(p) else { continue }
            let size = ((try? fm.attributesOfItem(atPath: p))?[.size] as? NSNumber)?.int64Value ?? 0
            if (try? fm.removeItem(atPath: p)) != nil { bytes += size; files += 1 }
        }
        for e in store.entries where e.audioFile != nil && !e.hasAudio { store.update(e.id) { $0.audioFile = nil } }
        log("видалено звук \(files) диктовок (\(fileSize(bytes, forLog: true)))")
        bar.show(.message(icon: "checkmark", tint: .accent, title: T("Записи видалено"), detail: T("звільнено {0}", fileSize(bytes))), hideAfter: 2.5)
        updateAudioUsage()
        refresh()
    }

    /// Видалити Voice повністю: автозапуск, дозволи macOS, усі дані (історія, ключ, словник, записи, налаштування,
    /// журнал) і саму програму. Теку signing (сертифікати для збирання з коду) не чіпаємо — це не дані програми.
    private func uninstall() {
        menuPanel.close(animated: false)
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.alertStyle = .critical
        a.messageText = T("Видалити Voice і всі дані?")
        a.informativeText = T("Це не скасувати.")
        a.addButton(withTitle: T("Видалити все"))
        a.addButton(withTitle: T("Скасувати"))
        a.buttons.first?.hasDestructiveAction = true
        guard a.runModal() == .alertFirstButtonReturn else { return }
        log("видаляю Voice повністю")
        shutdown()
        try? SMAppService.mainApp.unregister()
        let fm = FileManager.default
        for n in (try? fm.contentsOfDirectory(atPath: dataDir)) ?? [] where n != "signing" {
            try? fm.removeItem(atPath: dataDir + "/" + n)
        }
        if ((try? fm.contentsOfDirectory(atPath: dataDir)) ?? []).isEmpty { try? fm.removeItem(atPath: dataDir) }
        try? fm.removeItem(atPath: logPath)
        if let id = Bundle.main.bundleIdentifier {
            UserDefaults.standard.removePersistentDomain(forName: id)
            try? fm.removeItem(atPath: home + "/Library/Preferences/\(id).plist")
            // дозволи (мікрофон, універсальний доступ), видані саме Voice
            let t = Process()
            t.executableURL = URL(fileURLWithPath: "/usr/bin/tccutil")
            t.arguments = ["reset", "All", id]
            try? t.run()
            t.waitUntilExit()
        }
        // сама програма — після виходу (поки працює, її файли зайняті)
        let app = Bundle.main.bundlePath
        if app.hasSuffix("/Voice.app") {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: "/bin/sh")
            p.arguments = ["-c", "sleep 1; /bin/rm -rf \"$0\"", app]
            try? p.run()
        }
        NSApp.terminate(nil)
    }

    private func menuActions() -> MenuActions {
        var a = MenuActions()
        a.copy = { [weak self] e in
            guard let self else { return }
            self.copy(e)
            withAnimation(.easeOut(duration: 0.15)) { self.menuModel.copiedId = e.id }
            self.menuPanel.closeSoon(0.65)
        }
        a.paste = { [weak self] e in
            guard let self, let t = e.text, !t.isEmpty else { return }
            self.menuPanel.close(animated: false)
            self.deliver(t) { [weak self] pasted in
                guard let self, !pasted, self.phase == .idle else { return }
                self.bar.show(.message(icon: "doc.on.clipboard", tint: .accent, title: T("Текст у буфері"), detail: T("встав ⌘V")), hideAfter: 2.5)
            }
        }
        a.retry = { [weak self] e in self?.retry(e.id, auto: false) }
        a.openHistory = { [weak self] e in
            guard let self else { return }
            self.menuPanel.close(animated: false)
            if let e {
                self.historyUI.query = ""
                self.historyUI.select(e.id)
            }
            self.history.show()
        }
        a.openSettings = { [weak self] in self?.openSettings(nil) }
        a.openDashboard = { [weak self] in
            self?.menuPanel.close(animated: false)
            if let u = URL(string: "https://www.assemblyai.com/dashboard/home") { NSWorkspace.shared.open(u) }
        }
        a.checkCredit = { [weak self] in self?.askCredit() }
        a.openPermissions = { [weak self] in
            self?.menuPanel.close(animated: false)
            self?.openPermissions()
        }
        a.setKey = { [weak self] in self?.openSettings(.dictation) }
        a.getKey = { [weak self] in
            self?.menuPanel.close(animated: false)
            self?.openKeysPage()
        }
        a.stop = { [weak self] in
            self?.menuPanel.close(animated: false)
            self?.stopRecording()
        }
        a.cancel = { [weak self] in
            self?.cancelRecording()
            self?.menuPanel.close()
        }
        a.update = { [weak self] in self?.updater.install() }
        a.openReleasePage = { [weak self] in
            self?.menuPanel.close(animated: false)
            self?.updater.openReleasePage()
        }
        a.quit = { [weak self] in self?.quit() }
        return a
    }

    func menuNeedsUpdate(_ m: NSMenu) { rebuildMenu() }

    private func rebuildMenu() {
        menu.removeAllItems()
        if let r = updateModel.release {
            menu.addItem(action(T("Оновити до {0}", r.version), #selector(updateFromMenu), enabled: !updateModel.busy))
            menu.addItem(.separator())
        }
        let title = NSMenuItem(title: "Voice", action: nil, keyEquivalent: "")
        title.attributedTitle = NSAttributedString(string: "Voice", attributes: [.font: NSFont.systemFont(ofSize: 13, weight: .bold)])
        title.isEnabled = false
        menu.addItem(title)
        let status = NSMenuItem(title: statusText(), action: nil, keyEquivalent: "")
        status.isEnabled = false
        menu.addItem(status)
        if !axTrusted || mic != "authorized" {
            menu.addItem(action(T("Відкрити налаштування"), #selector(openPermissions)))
        }
        menu.addItem(.separator())

        menu.addItem(action(T("Налаштування…"), #selector(openSettingsMenu)))
        menu.addItem(action(T("Історія диктовок…"), #selector(openHistory), key: "h"))
        let last = store.lastWithText != nil
        menu.addItem(action(T("Вставити останнє"), #selector(pasteLastMenu), key: "v", enabled: last))
        menu.addItem(action(T("Скопіювати останнє"), #selector(copyLastMenu), key: "c", enabled: last))
        if phase == .recording { menu.addItem(action(T("Скасувати запис (Esc)"), #selector(cancelRecording))) }

        let recent = store.entries.filter { $0.hasText && $0.status != .discarded }.prefix(5)
        if !recent.isEmpty {
            menu.addItem(.separator())
            let head = NSMenuItem(title: T("Останні, клік копіює"), action: nil, keyEquivalent: "")
            head.isEnabled = false
            menu.addItem(head)
            for e in recent {
                let i = action("\(Fmt.time.string(from: e.ts))   \(snippet(e.text, 46))", #selector(copyRecent(_:)))
                i.representedObject = e.id
                i.toolTip = e.text
                menu.addItem(i)
            }
        }
        menu.addItem(.separator())

        let keyMenu = NSMenu()
        for k in TriggerKey.all {
            let i = action(T(k.menuTitle), #selector(setTrigger(_:)))
            i.representedObject = k.id
            i.state = k.id == trigger.id ? .on : .off
            keyMenu.addItem(i)
        }
        let keyItem = NSMenuItem(title: T("Клавіша: двічі {0}", T(trigger.title)), action: nil, keyEquivalent: "")
        keyItem.submenu = keyMenu
        menu.addItem(keyItem)

        let styleMenu = NSMenu()
        for s in BarStyle.allCases {
            let i = action(T(s.title), #selector(setStyle(_:)))
            i.representedObject = s.rawValue
            i.state = s == bar.model.style ? .on : .off
            styleMenu.addItem(i)
        }
        styleMenu.addItem(.separator())
        styleMenu.addItem(action(T("Показати"), #selector(showStyle), enabled: phase == .idle))
        let styleItem = NSMenuItem(title: T("Вигляд смужки: {0}", T(bar.model.style.title)), action: nil, keyEquivalent: "")
        styleItem.submenu = styleMenu
        menu.addItem(styleItem)

        menu.addItem(action(T("Звуки: {0}…", T(sounds.set.title)), #selector(openSounds)))
        menu.addItem(.separator())
        menu.addItem(action(T("Вийти з Voice"), #selector(quit)))
    }

    private func statusText() -> String {
        if !axTrusted { return T("Потрібен дозвіл: Універсальний доступ") }
        if mic != "authorized" { return T("Потрібен дозвіл: Мікрофон") }
        switch phase {
        case .recording: return T("Запис… {0} зупиняє, Esc скасовує", T(trigger.title))
        case .transcribing: return T("Розпізнаю…")
        case .idle: return T("Готовий · двічі {0}, щоб диктувати", T(trigger.title))
        }
    }

    private func action(_ title: String, _ sel: Selector, key: String = "", enabled: Bool = true) -> NSMenuItem {
        let i = NSMenuItem(title: title, action: sel, keyEquivalent: key)
        if !key.isEmpty { i.keyEquivalentModifierMask = [.control, .option] }
        i.target = self
        i.isEnabled = enabled
        return i
    }

    @objc private func openPermissions() {
        let pane = axTrusted ? "Privacy_Microphone" : "Privacy_Accessibility"
        if let u = URL(string: "x-apple.systempreferences:com.apple.preference.security?" + pane) {
            NSWorkspace.shared.open(u)
        }
    }

    @objc private func openHistory() { history.show() }

    /// Правий клік → «Налаштування…».
    @objc private func openSettingsMenu() {
        DispatchQueue.main.async { [weak self] in self?.openSettings(nil) }
    }

    /// Вікно налаштувань (на розділі `section`, якщо задано): свіжі словник, автозапуск, записи;
    /// ключ AssemblyAI з буфера — одразу в поле.
    private func openSettings(_ section: SettingsSection?) {
        menuPanel.close(animated: false)
        if let o = onboarding, o.isOpen { o.show(); return }
        let m = settingsModel
        if !settingsWindow.isOpen {
            m.keyEdit = .none
            m.keyInput = ""
            m.keyOffline = false
            for k in keyRecheck where loadKeys().contains(k) { checkKeyNow(k) }
        }
        syncMenuModel()
        m.vocabularySize = Vocabulary.load().terms.count
        m.login = SMAppService.mainApp.status
        updateAudioUsage(force: true)
        // ключів немає — поле одразу відкрите: ключ із буфера — туди
        if loadKeys().isEmpty && m.keyInput.isEmpty { m.keyInput = clipboardKey() ?? "" }
        settingsWindow.show(section)
    }
    @objc private func pasteLastMenu() { pasteLast() }
    @objc private func copyLastMenu() { copyLast() }

    @objc private func copyRecent(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String, let e = store.entry(id) else { return }
        copy(e)
        if phase == .idle { bar.show(.message(icon: "checkmark", tint: .accent, title: T("Скопійовано"), detail: snippet(e.text, 26)), hideAfter: 1.5) }
    }

    @objc private func setTrigger(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String else { return }
        applyTrigger(id)
    }

    @objc private func setStyle(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let s = BarStyle(rawValue: raw) else { return }
        applyStyle(s)
    }

    private func applyTrigger(_ id: String) {
        guard id != settings.trigger else { return }
        settings.trigger = id
        settings.save()
        keys.trigger = trigger
        log("клавіша: двічі \(trigger.title)")
        refresh()
    }

    /// «‹ Назад» у вікні: закрити його і відкрити панель під значком (на потрібній сторінці).
    private func backToPanel(from close: (App) -> Void, page: MenuPage) {
        close(self)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
            guard let self else { return }
            self.prepareMenuModel()
            self.menuModel.page = page
            self.menuPanel.open()
        }
    }

    private func openKeysPage() {
        if let u = URL(string: assemblyKeysURL) { NSWorkspace.shared.open(u) }
    }

    // MARK: - Ключі AssemblyAI (налаштування → «Ключі AssemblyAI»)

    /// Рядки списку ключів: стан — з останньої перевірки; ключ останньої вдалої диктовки теж «працює».
    private func keyRows(_ list: [String]) -> [KeyRow] {
        list.enumerated().map { i, k in
            var st = keyStates[k] ?? .unknown
            if st == .unknown, let g = lastGoodKey, keyTail(k) == g { st = .works }
            return KeyRow(index: i, tail: keyTail(k), state: st)
        }
    }

    /// Ключ AssemblyAI у буфері, якого ще немає в списку (його — одразу в поле).
    private func clipboardKey() -> String? {
        let clip = (NSPasteboard.general.string(forType: .string) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return looksLikeKey(clip) && !loadKeys().contains(clip) ? clip : nil
    }

    /// keys.txt — лише для власника, по ключу в рядку.
    private func writeKeys(_ list: [String]) {
        let fm = FileManager.default
        try? fm.createDirectory(atPath: dataDir, withIntermediateDirectories: true)
        let text = list.isEmpty ? "" : list.joined(separator: "\n") + "\n"
        fm.createFile(atPath: keysPath, contents: Data(text.utf8), attributes: [.posixPermissions: 0o600])
        try? fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: keysPath)
    }

    /// «Додати ключ» / олівець: відкрити поле в цьому рядку.
    private func startKeyEdit(_ e: KeyEdit) {
        settingsModel.keyInput = clipboardKey() ?? ""
        settingsModel.keyEdit = e
    }

    /// «Зберегти»: заміна — на тому самому місці, новий — у кінець (без повторів). Далі перевірка в AssemblyAI.
    private func saveKey(_ key: String) {
        var list = loadKeys()
        if case .edit(let i) = settingsModel.keyEdit, i < list.count {
            let old = list[i]
            list[i] = key
            list = list.enumerated().filter { $0.offset == i || $0.element != key }.map { $0.element }
            keyStates[old] = nil
            keyRecheck.remove(old)
            if lastGoodKey == keyTail(old) { lastGoodKey = keyTail(key) }
            log("ключ AssemblyAI замінено: …\(keyTail(old)) → …\(keyTail(key))")
        } else {
            if !list.contains(key) { list.append(key) }
            if list.count == 1 { lastGoodKey = keyTail(key) }
            log("ключ AssemblyAI додано (…\(keyTail(key)))")
        }
        writeKeys(list)
        settingsModel.keyEdit = .none
        settingsModel.keyInput = ""
        settingsModel.keyOffline = false
        checkKeyNow(key)
    }

    /// Кошик → «Так»: прибрати ключ (останній не прибирається).
    private func deleteKey(_ i: Int) {
        var list = loadKeys()
        settingsModel.keyEdit = .none
        guard list.count > 1, i < list.count else { refresh(); return }
        let k = list.remove(at: i)
        keyStates[k] = nil
        keyRecheck.remove(k)
        if lastGoodKey == keyTail(k) { lastGoodKey = nil }
        writeKeys(list)
        log("ключ AssemblyAI видалено (…\(keyTail(k)))")
        refresh()
    }

    private func checkKeyNow(_ key: String) {
        keyStates[key] = .checking
        refresh()
        let report: (Bool?) -> Void = { [weak self] ok in self?.keyChecked(key, ok) }
        Task.detached {
            let ok = await checkKey(key)
            DispatchQueue.main.async { report(ok) }
        }
    }

    private func keyChecked(_ key: String, _ ok: Bool?) {
        log("перевірка ключа …\(keyTail(key)): \(ok.map { $0 ? "працює" : "не прийнято" } ?? "не з'ясовано")")
        switch ok {
        case true?: keyStates[key] = .works
        case false?: keyStates[key] = .rejected
        case nil: keyStates[key] = .unknown
        }
        if ok == nil { keyRecheck.insert(key) } else { keyRecheck.remove(key) }
        // поки перевіряли, ключ могли прибрати — тоді про зв'язок не кажемо
        if ok == nil && loadKeys().contains(key) { settingsModel.keyOffline = true }
        refresh()
    }

    private func applyLanguage(_ id: String) {
        guard id != settings.language, Settings.languages.contains(id) else { return }
        settings.language = id
        settings.save()
        log("мова диктовки: \(id)")
        refresh()
    }

    /// Залишок із кабінету AssemblyAI (API його не віддає): далі Voice рахує від цього числа.
    private func askCredit() {
        menuPanel.close(animated: false)
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = T("Залишок у кабінеті AssemblyAI")
        a.informativeText = T("Перепиши число з кабінету, наприклад 49,72.")
        let f = NSTextField(frame: NSRect(x: 0, y: 0, width: 220, height: 24))
        let left = String(format: "%.2f", UsageStats(store.entries, credit: settings.credit).left)
        f.stringValue = L10n.shared.lang == .en ? left : left.replacingOccurrences(of: ".", with: ",")
        a.accessoryView = f
        a.addButton(withTitle: T("Зберегти"))
        a.addButton(withTitle: T("Скасувати"))
        a.window.initialFirstResponder = f
        guard a.runModal() == .alertFirstButtonReturn, let v = parseUsd(f.stringValue) else { return }
        settings.credit = CreditCheck(usd: v, at: Date())
        settings.save()
        log("залишок звірено з кабінетом: \(usd(v))")
        refresh()
    }

    /// Login Items macOS. Якщо там Voice вимкнено руками, macOS просить дозволу — відкриваємо це місце.
    private func applyLaunchAtLogin(_ on: Bool) {
        let app = SMAppService.mainApp
        do {
            if on { try app.register() } else { try app.unregister() }
        } catch {
            log("автозапуск: \(error.localizedDescription)")
        }
        settingsModel.login = app.status
        log("автозапуск: \(on ? "увімкнено" : "вимкнено") (\(app.status.rawValue))")
        if on && app.status == .requiresApproval { SMAppService.openSystemSettingsLoginItems() }
    }

    /// Обрати вигляд смужки й одразу показати її (повторний вибір того самого — просто показати).
    private func applyStyle(_ s: BarStyle) {
        if s != bar.model.style {
            settings.style = s.rawValue
            settings.save()
            bar.model.style = s
            log("вигляд смужки: \(s.title)")
        }
        previewBar()
        refresh()
    }

    @objc private func showStyle() { previewBar() }

    /// Обрати місце смужки й одразу показати її там (повторний вибір того самого — просто показати).
    /// Іде диктовка — смужка просто переїжджає; інакше ховається одразу й з'являється на новому місці.
    private func applyPlace(_ p: BarPlace) {
        if p != bar.model.place {
            settings.barPosition = p.rawValue
            settings.save()
            if phase == .idle { bar.hideNow() }
            bar.setPlace(p)
            log("місце смужки: \(p.rawValue)")
        }
        previewBar()
        refresh()
    }

    /// «Звуки» — вікно налаштувань на розділі звуків: послухати всі набори й обрати.
    @objc private func openSounds() {
        DispatchQueue.main.async { [weak self] in self?.openSettings(.sounds) }
    }

    private func applySoundSet(_ s: SoundSet) {
        guard s != sounds.set else { return }
        settings.soundSet = s.rawValue
        settings.save()
        sounds.use(s)
        log("звуки: \(s.title)")
        refresh()
    }

    /// Мова інтерфейсу: одразу всі вікна, панель, смужка, меню.
    private func applyUILanguage(_ id: String) {
        guard id != settings.uiLanguage, Settings.languages.contains(id) else { return }
        settings.uiLanguage = id
        settings.save()
        L10n.shared.use(id)
        settingsWindow.retitle()
        log("мова інтерфейсу: \(id)")
        refresh()
    }

    /// Новий ліміт записів (повзунок відпущено). Менший, ніж був, — одразу прибрати зайве.
    private func applyAudioLimit(_ mb: Int) {
        let old = settings.audioLimitMb
        guard mb != old else { return }
        settings.audioLimitMb = mb
        settings.save()
        log("ліміт записів: \(mb == 0 ? "без обмежень" : "\(mb) МБ")")
        if mb > 0 && (old == 0 || mb < old) { autoCleanAudio() }
        updateAudioUsage()
    }

    private func settingsActions() -> SettingsActions {
        var a = SettingsActions()
        a.saveKey = { [weak self] k in self?.saveKey(k) }
        a.startKeyEdit = { [weak self] e in self?.startKeyEdit(e) }
        a.deleteKey = { [weak self] i in self?.deleteKey(i) }
        a.getKey = { [weak self] in self?.openKeysPage() }
        a.setLanguage = { [weak self] l in self?.applyLanguage(l) }
        a.setTrigger = { [weak self] k in self?.applyTrigger(k.id) }
        a.openVocabulary = {
            ensureVocabularyFile()
            NSWorkspace.shared.open(URL(fileURLWithPath: vocabularyPath))
        }
        a.setUILanguage = { [weak self] l in self?.applyUILanguage(l) }
        a.setStyle = { [weak self] s in self?.applyStyle(s) }
        a.setPlace = { [weak self] p in self?.applyPlace(p) }
        a.setAudioLimit = { [weak self] mb in self?.applyAudioLimit(mb) }
        a.deleteAudio = { [weak self] in self?.deleteAudio() }
        a.setLaunchAtLogin = { [weak self] on in self?.applyLaunchAtLogin(on) }
        a.uninstall = { [weak self] in self?.uninstall() }
        a.checkUpdates = { [weak self] in self?.updater.check() }
        a.update = { [weak self] in self?.updater.install() }
        a.openReleasePage = { [weak self] in self?.updater.openReleasePage() }
        a.sectionShown = { [weak self] s in
            guard let self else { return }
            if s == .records { self.updateAudioUsage() }
            if s == .dictation { self.settingsModel.vocabularySize = Vocabulary.load().terms.count }
            if s == .system { self.settingsModel.login = SMAppService.mainApp.status }
        }
        return a
    }

    // MARK: - Перший ключ

    private func showOnboarding() {
        var a = OnboardingActions()
        a.check = { [weak self] k in self?.onboardingCheck(k) }
        a.openSignup = { if let u = URL(string: assemblySignupURL) { NSWorkspace.shared.open(u) } }
        a.openKeys = { [weak self] in self?.openKeysPage() }
        a.quit = { [weak self] in self?.quit() }
        let o = OnboardingWindowController(actions: a)
        o.onCancel = { [weak self] in
            log("вікно першого ключа закрито — виходжу")
            self?.quit()
        }
        onboarding = o
        o.show()
    }

    /// «Перевірити й почати»: лише ключ, який AssemblyAI прийняв, — зберегти й почати.
    private func onboardingCheck(_ key: String) {
        guard let o = onboarding else { return }
        o.model.error = nil
        o.model.checking = true
        let report: (Bool?) -> Void = { [weak self] ok in self?.onboardingChecked(key, ok) }
        Task.detached {
            let ok = await checkKey(key)
            DispatchQueue.main.async { report(ok) }
        }
    }

    private func onboardingChecked(_ key: String, _ ok: Bool?) {
        guard let o = onboarding else { return }
        o.model.checking = false
        log("перевірка першого ключа …\(keyTail(key)): \(ok.map { $0 ? "працює" : "не прийнято" } ?? "немає зв'язку")")
        switch ok {
        case true?:
            saveKeyFirst(key)
            lastGoodKey = keyTail(key)
            keyStates[key] = .works
            log("ключ AssemblyAI збережено (…\(keyTail(key)))")
            o.finish()
            onboarding = nil
            refresh()
            bar.show(.message(icon: "checkmark", tint: .success, title: T("Ключ працює"), detail: T("можна диктувати")), hideAfter: 2.5)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                guard let self, self.phase == .idle, !self.menuPanel.isOpen else { return }
                self.prepareMenuModel()
                self.menuPanel.open()
            }
        case false?:
            o.model.error = OnboardingModel.rejectedText
        case nil:
            o.model.error = OnboardingModel.offlineText
        }
    }

    /// Вихід (з меню або від kill): запис, що йде, закривається як слід і лишається в історії.
    func shutdown() {
        if phase == .recording, let id = current {
            recTimer?.invalidate()
            let samples = recorder.stop()
            live?.cancel()
            live = nil
            let audioS = Double(samples.count) / Double(wavRate)
            if audioS >= minRecordingSeconds {
                store.update(id) { e in
                    e.status = .failed
                    e.audioS = audioS
                    e.error = "Перервано: Voice закрився посеред запису"
                    e.retryable = true
                }
            } else {
                discard(id)
            }
        }
        log("вихід")
    }

    @objc private func quit() {
        shutdown()
        NSApp.terminate(nil)
    }
}
