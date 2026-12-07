// Ліміт записів: звук диктовок не росте без краю. Коли теку audio/ займає більше за ліміт (settings.json
// "audio_limit_mb", типово 300 МБ; 0 — без обмежень), Voice видаляє найстаріші записи — одразу до 80 % ліміту,
// із запасом, щоб не чистити після кожної диктовки. Текст лишається в історії.
// Черга на видалення:
//   1. файли в audio/, яких не знає жодна диктовка (найстаріші за часом зміни);
//   2. звук звичайних диктовок — найстаріші першими;
//   3. лише коли нічого іншого не лишилось — нерозпізнані (failed): їх ще можна розпізнати.
// Не чіпаємо диктовку, що саме записується, розпізнається, повторюється чи грає.
// Перевірка — на старті, після кожної диктовки чи повтору і коли ліміт зменшили (App.autoCleanAudio).
import Foundation

struct AudioFile {
    let path: String
    let bytes: Int64
    let modified: Date
    var name: String { (path as NSString).lastPathComponent }
}

/// Файли в теці записів (без підтек).
func listAudioFiles(_ dir: String = audioDir) -> [AudioFile] {
    let fm = FileManager.default
    var out: [AudioFile] = []
    for n in (try? fm.contentsOfDirectory(atPath: dir)) ?? [] {
        let p = dir + "/" + n
        guard let a = try? fm.attributesOfItem(atPath: p), (a[.type] as? FileAttributeType) == .typeRegular else { continue }
        out.append(AudioFile(path: p, bytes: (a[.size] as? NSNumber)?.int64Value ?? 0,
                             modified: (a[.modificationDate] as? Date) ?? .distantPast))
    }
    return out
}

/// Чий це запис: диктовка з історії (лише те, що потрібно для черги).
struct AudioOwner {
    let id: String
    let file: String          // ім'я файлу в audio/
    let ts: Date
    let failed: Bool          // не розпізналось — ще можна розпізнати
    let busy: Bool            // саме записується чи розпізнається
}

/// Скільки займають записи.
func audioUsage(_ files: [AudioFile]) -> (bytes: Int64, files: Int) {
    (files.reduce(0) { $0 + $1.bytes }, files.count)
}

/// Що видалити, щоб записи вмістилися в ліміт: порожньо, якщо ліміту немає (0) або його не перевищено.
/// `keep` — id диктовок, яких не чіпати (крім тих, що й так записуються чи розпізнаються).
func audioCleanupPlan(files: [AudioFile], owners: [AudioOwner], keep: Set<String>, limitBytes: Int64) -> [AudioFile] {
    guard limitBytes > 0 else { return [] }
    var total = audioUsage(files).bytes
    guard total > limitBytes else { return [] }
    let target = limitBytes * 8 / 10
    // диктовки за іменем файлу (усі записи лежать в audio/)
    var byFile: [String: [AudioOwner]] = [:]
    for o in owners { byFile[o.file, default: []].append(o) }
    var orphans: [AudioFile] = []
    var done: [(AudioFile, Date)] = []
    var failed: [(AudioFile, Date)] = []
    for f in files {
        guard let os = byFile[f.name], !os.isEmpty else { orphans.append(f); continue }
        if os.contains(where: { $0.busy || keep.contains($0.id) }) { continue }
        let ts = os.map { $0.ts }.min() ?? f.modified
        if os.contains(where: { $0.failed }) { failed.append((f, ts)) } else { done.append((f, ts)) }
    }
    let queue = orphans.sorted { $0.modified < $1.modified }
        + done.sorted { $0.1 < $1.1 }.map { $0.0 }
        + failed.sorted { $0.1 < $1.1 }.map { $0.0 }
    var out: [AudioFile] = []
    for f in queue {
        if total <= target { break }
        out.append(f)
        total -= f.bytes
    }
    return out
}
