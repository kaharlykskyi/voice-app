// Словник: терміни, які розпізнавач має писати саме так (API, Shell, Laravel…), і заміни для того,
// що він усе одно чує по-своєму («этапи» → «API»). Файл читається перед кожною диктовкою,
// тож правки діють одразу, без перезапуску.
import Foundation

let vocabularyPath = dataDir + "/dictionary.txt"

private let vocabularyTemplate = """
# Словник Voice. Правки діють з наступної диктовки.
#
# Термін: один на рядок, так, як його треба писати.
#   Laravel
# Заміна: що пише розпізнавач (через кому), потім «=» і як треба.
#   шел, шела, шеле = Shell
# Регістр не важливий, замінюються лише цілі слова. Рядок із «#» на початку не читається.

"""

/// Створити файл словника з поясненням, якщо його ще немає.
func ensureVocabularyFile() {
    guard !FileManager.default.fileExists(atPath: vocabularyPath) else { return }
    try? FileManager.default.createDirectory(atPath: dataDir, withIntermediateDirectories: true)
    try? vocabularyTemplate.write(toFile: vocabularyPath, atomically: true, encoding: .utf8)
}

struct Vocabulary {
    /// Підказка AssemblyAI (keyterms_prompt): до 100 термінів, кожен до 50 символів.
    var terms: [String] = []
    private var fixes: [(NSRegularExpression, String)] = []

    static func load() -> Vocabulary {
        guard let s = try? String(contentsOfFile: vocabularyPath, encoding: .utf8) else { return Vocabulary() }
        return parse(s)
    }

    /// Рядок «Shell» — термін. Рядок «шел, шела = Shell» — заміна (і «Shell» теж стає терміном). «#» — коментар.
    static func parse(_ s: String) -> Vocabulary {
        var v = Vocabulary()
        for raw in s.split(whereSeparator: \.isNewline) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty, !line.hasPrefix("#") else { continue }
            let parts = line.split(separator: "=", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
            // рядок з одного «=» (чи «==») — частин немає: пропустити, а не впасти
            guard let term = parts.last, !term.isEmpty else { continue }
            if !v.terms.contains(term) { v.terms.append(term) }
            guard parts.count == 2 else { continue }
            for heard in parts[0].split(separator: ",").map({ $0.trimmingCharacters(in: .whitespaces) }) where !heard.isEmpty {
                let p = "(?<![\\p{L}\\p{N}])" + NSRegularExpression.escapedPattern(for: heard) + "(?![\\p{L}\\p{N}])"
                if let re = try? NSRegularExpression(pattern: p, options: .caseInsensitive) {
                    v.fixes.append((re, term))
                }
            }
        }
        v.terms = Array(v.terms.filter { $0.count <= 50 }.prefix(100))
        return v
    }

    /// Заміни цілими словами, без огляду на регістр. Слово з великої літери (початок речення) і замінюється з великої.
    func apply(_ s: String) -> String {
        fixes.reduce(s) { t, f in
            var out = t
            for m in f.0.matches(in: t, range: NSRange(t.startIndex..., in: t)).reversed() {     // з кінця: ранги попереду не зсуваються
                guard let r = Range(m.range, in: out) else { continue }
                var term = f.1
                if out[r].first?.isUppercase == true, let c = term.first, c.isLowercase { term = c.uppercased() + term.dropFirst() }
                out.replaceSubrange(r, with: term)
            }
            return out
        }
    }
}

// MARK: - Входи для перевірки порту на Rust (rust/vocabulary-rs)

/// Терміни словника з тексту `text` (як у dictionary.txt).
func vocabularyTerms(_ text: String) -> [String] { Vocabulary.parse(text).terms }

/// `s` після замін словника з тексту `text`.
func vocabularyApply(_ text: String, _ s: String) -> String { Vocabulary.parse(text).apply(s) }
