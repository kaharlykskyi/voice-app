// Мови інтерфейсу: українська (тексти в коді), англійська й російська — з таблиці shared/i18n/strings.json
// (у програмі вона лежить у Voice.app/Contents/Resources/strings.json; ту саму таблицю читає Windows-версія).
//   Ключ таблиці — точний український текст із коду; {0}, {1} — місця для значень:  T("Сьогодні {0}", x).
//   Множина — ключ «одна|кілька|багато» («слово|слова|слів»), значення — «word|words» чи «слово|слова|слов»:
//   P(n, "слово", "слова", "слів"). Українська й російська — правило 1 / 2–4 / 5+, англійська — 1 / решта.
//   Чого в таблиці немає — показується українською, тож порожнім не буває нічого.
// Журнал (Voice.log) лишається українським — це не інтерфейс. Причини збоїв в історії теж зберігаються
// українською, а перекладаються, коли їх показують.
import Foundation

enum UILang: String, CaseIterable {
    case uk, en, ru

    var locale: Locale {
        switch self {
        case .uk: return Locale(identifier: "uk_UA")
        case .en: return Locale(identifier: "en_US")
        case .ru: return Locale(identifier: "ru_RU")
        }
    }

    /// Назва мови нею самою — так її шукають у перемикачі.
    var name: String {
        switch self {
        case .uk: return "Українська"
        case .en: return "English"
        case .ru: return "Русский"
        }
    }
}

/// Мова інтерфейсу. Вікна стежать за `lang` і перемальовуються, щойно її змінили.
final class L10n: ObservableObject {
    static let shared = L10n()
    @Published private(set) var lang = UILang.uk
    private let table: [String: [String: String]]

    init() { table = Self.loadTable() }

    func use(_ id: String) {
        let l = UILang(rawValue: id) ?? .uk
        if l != lang { lang = l }
    }

    /// Переклад мовою інтерфейсу; nil — українська або перекладу немає.
    func lookup(_ key: String) -> String? {
        guard lang != .uk, let v = table[key]?[lang.rawValue], !v.isEmpty else { return nil }
        return v
    }

    private static func loadTable() -> [String: [String: String]] {
        guard let p = Bundle.main.path(forResource: "strings", ofType: "json"),
              let d = FileManager.default.contents(atPath: p),
              let o = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any] else { return [:] }
        var out: [String: [String: String]] = [:]
        for (k, v) in o {
            guard let m = v as? [String: Any] else { continue }
            out[k] = m.compactMapValues { $0 as? String }
        }
        return out
    }
}

/// Текст мовою інтерфейсу: T("Скасовано"), T("Сьогодні {0}, {1}", a, b).
func T(_ key: String, _ args: Any...) -> String {
    fill(L10n.shared.lookup(key) ?? key, args)
}

/// {0}, {1}… → значення (за один прохід: значення з «{1}» усередині нічого не зіпсує).
private func fill(_ template: String, _ args: [Any]) -> String {
    guard !args.isEmpty, template.contains("{") else { return template }
    var out = ""
    var i = template.startIndex
    while i < template.endIndex {
        if template[i] == "{", let close = template[i...].firstIndex(of: "}"),
           let n = Int(template[template.index(after: i)..<close]), n >= 0, n < args.count {
            out += "\(args[n])"
            i = template.index(after: close)
        } else {
            out.append(template[i])
            i = template.index(after: i)
        }
    }
    return out
}

/// Форма слова для числа n мовою інтерфейсу: P(5, "слово", "слова", "слів") → «слів» / «words» / «слов».
func P(_ n: Int, _ one: String, _ few: String, _ many: String) -> String {
    let l10n = L10n.shared
    guard let v = l10n.lookup("\(one)|\(few)|\(many)") else { return uaPlural(n, one, few, many) }
    let forms = v.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
    if l10n.lang == .en { return forms.count >= 2 && n != 1 ? forms[1] : forms[0] }
    return forms.count >= 3 ? uaPlural(n, forms[0], forms[1], forms[2]) : uaPlural(n, one, few, many)
}

// MARK: - Числа, розміри, час — мовою інтерфейсу

private let nbsp = "\u{00A0}"

/// Звичайні пробіли → нерозривні (число не відривається від слова).
func nb(_ s: String) -> String { s.replacingOccurrences(of: " ", with: nbsp) }

/// Пробіл одразу після `value` у `s` → нерозривний: «вистачить на ~80 год» не розірветься між 80 і «год».
func glue(_ s: String, _ value: String) -> String {
    guard let r = s.range(of: value + " ") else { return s }
    return s.replacingCharacters(in: r, with: value + nbsp)
}

/// 19.94 → «19,9» (англійською — «19.9»).
func num1(_ v: Double) -> String { L10n.shared.lang == .en ? String(format: "%.1f", v) : ua1(v) }

/// 1245 → «1 245» (англійською — «1,245»).
func digits(_ n: Int) -> String {
    L10n.shared.lang == .en ? groupDigits(n).replacingOccurrences(of: nbsp, with: ",") : groupDigits(n)
}

/// Число зі словом: numbered(23, "слово", "слова", "слів") → «23 слова», «23 words».
func numbered(_ n: Int, _ one: String, _ few: String, _ many: String) -> String {
    digits(n) + nbsp + P(n, one, few, many)
}

/// «23 слова» мовою інтерфейсу (wordsText у Support.swift — українською, для журналу й перевірок).
func wordsLabel(_ n: Int) -> String { numbered(n, "слово", "слова", "слів") }

/// $49,80 → «$49.80» англійською.
func money(_ v: Double) -> String { L10n.shared.lang == .en ? usd(v).replacingOccurrences(of: ",", with: ".") : usd(v) }

/// 45 → «45 с», 754 → «12 хв», 7980 → «2 год 13 хв» (як spokenTime, але мовою інтерфейсу).
func spoken(_ s: Double) -> String {
    let t = Int(s.rounded())
    if t < 60 { return nb(T("{0} с", t)) }
    let m = t / 60
    if m < 60 { return nb(T("{0} хв", m)) }
    return nb(m % 60 == 0 ? T("{0} год", m / 60) : T("{0} год {1} хв", m / 60, m % 60))
}

/// 860 000 → «840 КБ», 124 000 000 → «118 МБ», 1,3 млрд → «1,2 ГБ» (двійкові одиниці, як у Windows-версії).
/// `forLog` — українською для журналу, хоч би якою була мова інтерфейсу.
func fileSize(_ bytes: Int64, forLog: Bool = false) -> String {
    let tr: (String, Any) -> String = { k, v in forLog ? k.replacingOccurrences(of: "{0}", with: "\(v)") : T(k, v) }
    let one: (Double) -> String = { forLog ? ua1($0) : num1($0) }
    let b = Double(bytes), kb = 1024.0, mb = kb * 1024, gb = mb * 1024
    if b < mb { return nb(tr("{0} КБ", Int((b / kb).rounded(.up)))) }
    if b < gb { let v = b / mb; return nb(tr("{0} МБ", v < 10 ? one(v) : String(Int(v.rounded())))) }
    return nb(tr("{0} ГБ", one(b / gb)))
}

// MARK: - Дати

enum DateText {
    private static var cache: [String: DateFormatter] = [:]

    /// Дата мовою інтерфейсу. `uk` — шаблон для української й російської, `en` — для англійської
    /// (там місяць іде перед числом: «December 7»).
    static func format(_ d: Date, uk: String, en: String) -> String {
        let lang = L10n.shared.lang
        let pattern = lang == .en ? en : uk
        let key = lang.rawValue + "|" + pattern
        if let f = cache[key] { return f.string(from: d) }
        let f = DateFormatter()
        f.locale = lang.locale
        f.dateFormat = pattern
        cache[key] = f
        return f.string(from: d)
    }
}
