// Оновлення через інтернет (та сама схема, що й у Windows-версії).
//   Звідки: остання версія на GitHub (releases/latest), файл Voice-macOS.dmg. Для перевірок змінна VOICE_UPDATE_URL
//   підміняє адресу (той самий JSON; можна file:// чи http://127.0.0.1).
//   Коли: через 10 с після запуску, далі раз на 6 годин і на «Перевірити зараз». Збої мережі й ліміти GitHub —
//   лише в журнал.
//   Як (після «Оновити»): завантажити з поступом → звірити розмір і SHA-256 → дочекатися, поки Voice вільний
//   (не записує й не розпізнає) → підключити образ → перевірити підпис: має бути той самий, що в цієї програми,
//   інакше не ставимо → скопіювати поруч (.Voice-update.app) → відключити образ → стара тека стає .Voice-old.app,
//   нова стає на її місце, стара видаляється → перезапуск.
//   Карантину не чіпаємо: те, що завантажила сама програма, macOS карантином не позначає.
//
//   Voice --update-test <тека/Voice.app> — ті самі кроки (перевірка, завантаження, звірка, підміна) на копії програми,
//   без запуску Voice, без його даних і журналу: усе — у stdout/stderr.
import AppKit
import CryptoKit
import Foundation

let updateAPI = "https://api.github.com/repos/kaharlykskyi/voice-app/releases/latest"
let updateReleasesPage = "https://github.com/kaharlykskyi/voice-app/releases/latest"
let updateAssetName = "Voice-macOS.dmg"
let updateFirstCheck: Double = 10
let updateEvery: Double = 6 * 3600

// MARK: - Версії

/// Версія з Info.plist програми за шляхом `bundle` (без шляху — цієї програми).
func bundleVersion(_ bundle: String? = nil) -> String? {
    guard let bundle else { return Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String }
    return NSDictionary(contentsOfFile: bundle + "/Contents/Info.plist")?["CFBundleShortVersionString"] as? String
}

/// «v1.3.0» → ([1, 3, 0], nil); «1.3.0-dev» → ([1, 3, 0], "dev"). Нечислове в номері — 0.
private func versionParts(_ s: String) -> (nums: [Int], pre: String?) {
    var t = Substring(s.trimmingCharacters(in: .whitespaces))
    if t.first == "v" || t.first == "V" { t = t.dropFirst() }
    if let plus = t.firstIndex(of: "+") { t = t[..<plus] }
    var pre: String?
    if let dash = t.firstIndex(of: "-") {
        pre = String(t[t.index(after: dash)...])
        t = t[..<dash]
    }
    let nums = t.split(separator: ".", omittingEmptySubsequences: false).map { part in
        Int(String(part.prefix(while: { $0.isASCII && $0.isNumber }))) ?? 0
    }
    return (nums, pre)
}

/// Порівняння версій major.minor.patch: −1 (a старша за b), 0, 1 (a новіша). Літера «v» спереду не важить;
/// з хвостиком («1.3.0-dev») — нижча за ту саму без нього.
func compareVersions(_ a: String, _ b: String) -> Int {
    let x = versionParts(a), y = versionParts(b)
    for i in 0..<max(3, x.nums.count, y.nums.count) {
        let p = i < x.nums.count ? x.nums[i] : 0, q = i < y.nums.count ? y.nums[i] : 0
        if p != q { return p < q ? -1 : 1 }
    }
    switch (x.pre, y.pre) {
    case (nil, nil): return 0
    case (nil, _?): return 1
    case (_?, nil): return -1
    case let (p?, q?): return p == q ? 0 : (p < q ? -1 : 1)
    }
}

// MARK: - Відповідь GitHub

struct Release: Equatable {
    let version: String      // без «v»
    let page: String         // html_url: «Що нового», «Завантажити вручну»
    let url: URL             // browser_download_url файла Voice-macOS.dmg
    let size: Int64
    let sha256: String?      // з поля digest («sha256:<hex>»), якщо GitHub його дав
}

/// JSON releases/latest → версія й файл для Мака; nil — немає мітки чи файла Voice-macOS.dmg.
func parseRelease(_ data: Data, asset: String = updateAssetName) -> Release? {
    guard let o = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
          let tag = o["tag_name"] as? String, !tag.isEmpty,
          let assets = o["assets"] as? [[String: Any]],
          let a = assets.first(where: { $0["name"] as? String == asset }),
          let url = (a["browser_download_url"] as? String).flatMap(URL.init(string:)),
          ["https", "http", "file"].contains(url.scheme?.lowercased() ?? "") else { return nil }
    var version = tag
    if version.hasPrefix("v") || version.hasPrefix("V") { version.removeFirst() }
    var sha: String?
    if let d = a["digest"] as? String, d.lowercased().hasPrefix("sha256:") {
        let hex = d.dropFirst(7).lowercased()
        if hex.count == 64, hex.allSatisfy({ $0.isHexDigit }) { sha = hex }
    }
    return Release(version: version, page: o["html_url"] as? String ?? "", url: url,
                   size: (a["size"] as? NSNumber)?.int64Value ?? 0, sha256: sha)
}

/// SHA-256 файла (шматками по 1 МБ), шістнадцятково.
func sha256Hex(_ path: String) -> String? {
    guard let h = FileHandle(forReadingAtPath: path) else { return nil }
    defer { try? h.close() }
    var hasher = SHA256()
    while true {
        let chunk: Data?
        do { chunk = try h.read(upToCount: 1 << 20) } catch { return nil }
        guard let chunk, !chunk.isEmpty else { break }          // nil — кінець файла
        hasher.update(data: chunk)
    }
    return hasher.finalize().map { String(format: "%02x", $0) }.joined()
}

/// Завантажене збігається з тим, що обіцяв GitHub? nil — так; інакше причина для журналу.
func verifyDownload(_ path: String, _ r: Release) -> String? {
    let size = ((try? FileManager.default.attributesOfItem(atPath: path))?[.size] as? NSNumber)?.int64Value ?? -1
    if r.size > 0 && size != r.size { return "розмір не збігся (\(size) замість \(r.size) байтів)" }
    if let want = r.sha256 {
        guard let got = sha256Hex(path) else { return "не прочитав завантажене" }
        if got != want { return "SHA-256 не збігся" }
    }
    return nil
}

// MARK: - Підміна програми

/// Запустити інструмент і дочекатися; вивід (stdout і stderr разом) — для журналу.
@discardableResult
private func runTool(_ path: String, _ args: [String]) -> (status: Int32, out: String) {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: path)
    p.arguments = args
    let pipe = Pipe()
    p.standardOutput = pipe
    p.standardError = pipe
    p.standardInput = FileHandle.nullDevice
    do { try p.run() } catch { return (-1, "\(error)") }
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    p.waitUntilExit()
    return (p.terminationStatus, String(decoding: data, as: UTF8.self))
}

private func lastLine(_ s: String) -> String {
    s.split(whereSeparator: \.isNewline).last.map { String($0).trimmingCharacters(in: .whitespaces) } ?? ""
}

/// Вимога підпису програми (`codesign -d -r-`, рядок «designated => …»); nil — підпису немає.
func designatedRequirement(_ bundle: String) -> String? {
    let r = runTool("/usr/bin/codesign", ["-d", "-r-", bundle])
    guard r.status == 0 else { return nil }
    for line in r.out.split(whereSeparator: \.isNewline) where line.hasPrefix("designated => ") {
        return String(line.dropFirst("designated => ".count)).trimmingCharacters(in: .whitespaces)
    }
    return nil
}

/// Чи можна підмінити програму: у теку, де вона лежить, і в саму теку програми можна писати.
func bundleReplaceable(_ bundle: String) -> Bool {
    let dir = (bundle as NSString).deletingLastPathComponent
    return access(dir, W_OK) == 0 && access(bundle, W_OK) == 0
}

/// Поставити Voice.app з образу `dmg` замість `bundle` (версії `current`). `work` — тимчасова тека.
/// Повертає nil, якщо поставлено, інакше — причину для журналу. Довге (hdiutil, codesign, ditto) — не з головного потоку.
func installFromImage(_ dmg: String, bundle: String, current: String, work: String) -> String? {
    let fm = FileManager.default
    let dir = (bundle as NSString).deletingLastPathComponent
    guard bundleReplaceable(bundle) else { return "не вдалося: у теку \(dir) не можна писати" }
    let mnt = work + "/mnt"
    try? fm.createDirectory(atPath: mnt, withIntermediateDirectories: true)
    let attach = runTool("/usr/bin/hdiutil", ["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", mnt, dmg])
    guard attach.status == 0 else { return "не вдалося: образ не підключився (\(lastLine(attach.out)))" }
    var attached = true
    func detach() {
        guard attached else { return }
        attached = false
        if runTool("/usr/bin/hdiutil", ["detach", mnt, "-quiet"]).status != 0 {
            runTool("/usr/bin/hdiutil", ["detach", mnt, "-force", "-quiet"])
        }
    }
    defer { detach() }

    let src = mnt + "/Voice.app"
    guard fm.fileExists(atPath: src + "/Contents/Info.plist") else { return "не вдалося: в образі немає Voice.app" }
    let check = runTool("/usr/bin/codesign", ["--verify", "--strict", src])
    guard check.status == 0 else { return "не вдалося: підпис нової версії не пройшов перевірку (\(lastLine(check.out)))" }
    guard let mine = designatedRequirement(bundle), let theirs = designatedRequirement(src), mine == theirs else {
        return "інший підпис, не ставлю"
    }
    let newVersion = bundleVersion(src) ?? "?"
    guard compareVersions(newVersion, current) > 0 else { return "не вдалося: у файлі версія \(newVersion), не новіша за \(current)" }

    let staged = dir + "/.Voice-update.app"
    try? fm.removeItem(atPath: staged)
    let copy = runTool("/usr/bin/ditto", [src, staged])
    guard copy.status == 0 else {
        try? fm.removeItem(atPath: staged)
        return "не вдалося: не скопіювалось (\(lastLine(copy.out)))"
    }
    detach()
    guard runTool("/usr/bin/codesign", ["--verify", "--strict", staged]).status == 0 else {
        try? fm.removeItem(atPath: staged)
        return "не вдалося: копія не пройшла перевірку підпису"
    }

    let old = dir + "/.Voice-old.app"
    try? fm.removeItem(atPath: old)
    do {
        try fm.moveItem(atPath: bundle, toPath: old)
    } catch {
        try? fm.removeItem(atPath: staged)
        return "не вдалося: стара версія не відсунулась (\(error.localizedDescription))"
    }
    do {
        try fm.moveItem(atPath: staged, toPath: bundle)
    } catch {
        try? fm.moveItem(atPath: old, toPath: bundle)
        try? fm.removeItem(atPath: staged)
        return "не вдалося: нова версія не стала на місце (\(error.localizedDescription))"
    }
    try? fm.removeItem(atPath: old)
    return nil
}

/// Запустити програму знову, щойно цей процес закінчиться (не раніше: інакше новий Voice побачить старий і вийде).
func relaunchWhenGone(_ bundle: String) {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: "/bin/sh")
    p.arguments = ["-c", "sleep 1; i=0; while kill -0 \"$1\" 2>/dev/null && [ $i -lt 50 ]; do sleep 0.2; i=$((i+1)); done; /usr/bin/open \"$0\"",
                   bundle, String(getpid())]
    try? p.run()
}

// MARK: - «Оновлено до …» після перезапуску (settings.json, поле updated_from)

/// Запам'ятати, з якої версії оновлюємось (решту settings.json не чіпаємо).
func rememberUpdatedFrom(_ version: String, at path: String = settingsPath) {
    var o = (FileManager.default.contents(atPath: path).flatMap { try? JSONSerialization.jsonObject(with: $0) }) as? [String: Any] ?? [:]
    o["updated_from"] = version
    if let d = try? JSONSerialization.data(withJSONObject: o, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]) {
        try? d.write(to: URL(fileURLWithPath: path), options: .atomic)
    }
}

/// Версія, з якої оновились (і забути її, щоб «Оновлено до …» показалось один раз); nil — не оновлювались.
func takeUpdatedFrom(at path: String = settingsPath) -> String? {
    guard let d = FileManager.default.contents(atPath: path),
          var o = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any],
          let from = o.removeValue(forKey: "updated_from") else { return nil }
    if o.isEmpty {
        try? FileManager.default.removeItem(atPath: path)
    } else if let out = try? JSONSerialization.data(withJSONObject: o, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]) {
        try? out.write(to: URL(fileURLWithPath: path), options: .atomic)
    }
    return from as? String
}

// MARK: - Стан для панелі, налаштувань і меню

enum UpdateStage: Equatable {
    case none                 // нічого не робимо (є новіша — тоді «Оновити»)
    case downloading(Int)     // відсотки
    case installing           // звіряємо, чекаємо, поки Voice вільний, ставимо
    case failed               // «Не вдалося оновити.»
}

final class UpdateModel: ObservableObject {
    @Published var current: String
    @Published var release: Release?        // новіша версія, якщо знайшлась
    @Published var checking = false
    @Published var latest = false           // перевірка пройшла, новішої немає
    @Published var stage = UpdateStage.none

    init(current: String = bundleVersion() ?? "0.0.0") { self.current = current }

    var busy: Bool {
        switch stage {
        case .downloading, .installing: return true
        default: return false
        }
    }
}

// MARK: - Перевірка, завантаження, встановлення

final class Updater: NSObject, URLSessionDownloadDelegate {
    let model: UpdateModel
    let bundlePath: String
    var note: (String) -> Void = { log($0) }
    /// Voice не записує й не розпізнає — можна ставити.
    var isIdle: () -> Bool = { true }
    /// Нову версію поставлено на місце — далі перезапуск (у перевірці — лише звіт).
    var installed: (String) -> Void = { _ in }
    var failed: (String) -> Void = { _ in }
    var progress: (Int) -> Void = { _ in }
    private var timer: Timer?
    private var session: URLSession?
    private var work: String?
    private var file: String?
    private var waitingLogged = false
    private let queue = DispatchQueue(label: "voice.update")

    init(model: UpdateModel, bundlePath: String = Bundle.main.bundlePath) {
        self.model = model
        self.bundlePath = bundlePath
        super.init()
    }

    var apiURL: URL {
        if let s = ProcessInfo.processInfo.environment["VOICE_UPDATE_URL"], !s.isEmpty, let u = URL(string: s) { return u }
        return URL(string: updateAPI)!
    }

    /// Через 10 с — перша перевірка, далі раз на 6 годин.
    func start() {
        DispatchQueue.main.asyncAfter(deadline: .now() + updateFirstCheck) { [weak self] in self?.check() }
        let t = Timer(timeInterval: updateEvery, repeats: true) { [weak self] _ in self?.check() }
        RunLoop.main.add(t, forMode: .common)
        timer = t
    }

    /// Спитати GitHub про останню версію. `done` — розібрана відповідь (nil — не вдалося).
    func check(done: ((Release?) -> Void)? = nil) {
        guard !model.checking else { return }
        model.checking = true
        var req = URLRequest(url: apiURL, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 20)
        req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        req.setValue("Voice", forHTTPHeaderField: "User-Agent")
        let s = URLSession(configuration: .ephemeral)
        s.dataTask(with: req) { [weak self] data, resp, err in
            let status = (resp as? HTTPURLResponse)?.statusCode
            DispatchQueue.main.async { self?.checked(data, status, err, done) }
        }.resume()
        s.finishTasksAndInvalidate()
    }

    private func checked(_ data: Data?, _ status: Int?, _ err: Error?, _ done: ((Release?) -> Void)?) {
        model.checking = false
        let why: String?
        if let err {
            why = err.localizedDescription
        } else if let status, status != 200 {
            why = status == 403 || status == 429 ? "ліміт GitHub (HTTP \(status))" : "HTTP \(status)"
        } else {
            why = nil
        }
        guard why == nil, let data, let r = parseRelease(data) else {
            note("оновлення: перевірка не вдалася (\(why ?? "немає \(updateAssetName) у відповіді"))")
            done?(nil)
            return
        }
        let newer = compareVersions(r.version, model.current) > 0
        model.latest = !newer
        if newer {
            if !model.busy && model.release?.version != r.version {
                note("оновлення: є \(r.version)")
                model.stage = .none
                model.release = r
            } else if !model.busy {
                model.release = r
            }
        } else if !model.busy {
            model.release = nil
            model.stage = .none
        }
        done?(r)
    }

    /// «Оновити», «Спробувати ще», «Оновити до …»: завантажити й поставити.
    func install() {
        guard let r = model.release, !model.busy else { return }
        guard bundleReplaceable(bundlePath) else {
            return fail("не вдалося: у теку \((bundlePath as NSString).deletingLastPathComponent) не можна писати")
        }
        cleanup()
        let w = NSTemporaryDirectory() + "Voice-update-" + UUID().uuidString
        try? FileManager.default.createDirectory(atPath: w, withIntermediateDirectories: true)
        work = w
        waitingLogged = false
        setProgress(0)
        var req = URLRequest(url: r.url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 60)
        req.setValue("Voice", forHTTPHeaderField: "User-Agent")
        req.setValue("application/octet-stream", forHTTPHeaderField: "Accept")
        let s = URLSession(configuration: .ephemeral, delegate: self, delegateQueue: .main)
        session = s
        s.downloadTask(with: req).resume()
    }

    /// Сторінка версії на GitHub («Що нового», «Завантажити вручну»).
    func openReleasePage() {
        let page = model.release?.page ?? ""
        let ok = page.lowercased().hasPrefix("https://") || page.lowercased().hasPrefix("http://")
        if let u = URL(string: ok ? page : updateReleasesPage) { NSWorkspace.shared.open(u) }
    }

    private func setProgress(_ pct: Int) {
        let p = max(0, min(100, pct))
        if model.stage != .downloading(p) {
            model.stage = .downloading(p)
            progress(p)
        }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        guard session === self.session else { return }
        let total = totalBytesExpectedToWrite > 0 ? totalBytesExpectedToWrite : (model.release?.size ?? 0)
        if total > 0 { setProgress(Int(totalBytesWritten * 100 / total)) }
    }

    /// Файл, який дав URLSession, зникне одразу після виходу звідси — переносимо в свою теку.
    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        guard session === self.session, let w = work else { return }
        if let http = downloadTask.response as? HTTPURLResponse, http.statusCode != 200 { return }
        let dest = w + "/" + updateAssetName
        try? FileManager.default.removeItem(atPath: dest)
        if (try? FileManager.default.moveItem(at: location, to: URL(fileURLWithPath: dest))) != nil { file = dest }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard session === self.session else { return }
        session.finishTasksAndInvalidate()
        self.session = nil
        if let error { return fail("не вдалося: не завантажилось (\(error.localizedDescription))") }
        if let http = task.response as? HTTPURLResponse, http.statusCode != 200 {
            return fail("не вдалося: не завантажилось (HTTP \(http.statusCode))")
        }
        guard let path = file, let r = model.release else { return fail("не вдалося: не завантажилось") }
        setProgress(100)
        queue.async { [weak self] in
            let bad = verifyDownload(path, r)
            DispatchQueue.main.async { self?.downloaded(path, r, bad) }
        }
    }

    private func downloaded(_ path: String, _ r: Release, _ bad: String?) {
        if let bad {
            try? FileManager.default.removeItem(atPath: path)
            return fail("не вдалося: \(bad)")
        }
        note("оновлення: завантажено \(r.version)")
        model.stage = .installing
        whenIdle { [weak self] in self?.put(path, r) }
    }

    /// Запис чи розпізнавання не перериваємо: ставимо, щойно Voice вільний.
    private func whenIdle(_ go: @escaping () -> Void) {
        if isIdle() { return go() }
        if !waitingLogged {
            waitingLogged = true
            note("оновлення: чекаю, поки Voice закінчить диктовку")
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.whenIdle(go) }
    }

    private func put(_ path: String, _ r: Release) {
        guard let w = work else { return fail("не вдалося: немає тимчасової теки") }
        note("оновлення: ставлю \(r.version)")
        let bundle = bundlePath, current = model.current
        queue.async { [weak self] in
            let bad = installFromImage(path, bundle: bundle, current: current, work: w)
            DispatchQueue.main.async {
                guard let self else { return }
                self.cleanup()
                if let bad { return self.fail(bad) }
                // поки ставили, могла початися диктовка — перезапуск після неї
                self.whenIdle { [weak self] in self?.installed(r.version) }
            }
        }
    }

    private func fail(_ why: String) {
        note("оновлення: \(why)")
        session?.invalidateAndCancel()
        session = nil
        cleanup()
        model.stage = .failed
        failed(why)
    }

    private func cleanup() {
        if let w = work { try? FileManager.default.removeItem(atPath: w) }
        work = nil
        file = nil
    }
}

// MARK: - Voice --update-test <Voice.app>

/// Перевірити оновлення наживо на копії програми: перевірка → завантаження → звірка → підміна, без запуску.
/// Дані Voice (Application Support/Voice) і журнал не чіпаються; settings.json для «Оновлено до …» — тимчасовий.
func runUpdateTest(_ target: String) -> Never {
    let path = URL(fileURLWithPath: target).standardizedFileURL.resolvingSymlinksInPath().path
    let say = { (s: String) in FileHandle.standardError.write(Data((s + "\n").utf8)) }
    func finish(_ pairs: [(String, String)], _ code: Int32) -> Never {
        print(jobj(pairs))
        exit(code)
    }
    guard let current = bundleVersion(path) else { finish([("error", jstr("не програма: \(path)"))], 1) }
    // справжній Voice (той, що запущений, чи в «Програмах») не чіпаємо
    let running = NSRunningApplication.runningApplications(withBundleIdentifier: "com.8gate.voice")
        .compactMap { $0.bundleURL?.standardizedFileURL.resolvingSymlinksInPath().path }
    if running.contains(path) || path == home + "/Applications/Voice.app" || path == "/Applications/Voice.app" {
        finish([("error", jstr("це справжній Voice, перевіряй на копії: \(path)"))], 1)
    }
    let model = UpdateModel(current: current)
    let u = Updater(model: model, bundlePath: path)
    u.note = say
    var shown = -1
    u.progress = { p in
        if p / 25 != shown / 25 || p == 100 && shown != 100 { shown = p; say("завантаження: \(p)%") }
    }
    u.failed = { why in finish([("current", jstr(current)), ("error", jstr(why))], 1) }
    u.installed = { v in
        // «Оновлено до …»: запис і прочитання updated_from — у тимчасовому settings.json
        let tmp = NSTemporaryDirectory() + "voice-update-test-settings-\(getpid()).json"
        rememberUpdatedFrom(current, at: tmp)
        let back = takeUpdatedFrom(at: tmp)
        let gone = !FileManager.default.fileExists(atPath: tmp)
        finish([("result", jstr("installed")), ("from", jstr(current)), ("release", jstr(v)),
                ("bundle_version", jstr(bundleVersion(path))), ("updated_from", jstr(back)), ("updated_from_cleared", jbool(gone)),
                ("old_left", jbool(FileManager.default.fileExists(atPath: (path as NSString).deletingLastPathComponent + "/.Voice-old.app"))),
                ("signature_ok", jbool(runTool("/usr/bin/codesign", ["--verify", "--strict", path]).status == 0))], 0)
    }
    say("перевіряю: \(u.apiURL.absoluteString) (зараз \(current))")
    u.check { r in
        guard let r else { finish([("current", jstr(current)), ("error", jstr("перевірка не вдалася"))], 1) }
        guard model.release != nil else {
            finish([("current", jstr(current)), ("latest", jstr(r.version)), ("result", jstr("up to date"))], 0)
        }
        say("є \(r.version): \(r.url.absoluteString) (\(r.size) байтів, sha256 \(r.sha256 ?? "немає"))")
        u.install()
    }
    dispatchMain()
}
