// Рахунок кредитів AssemblyAI без інтерфейсу: звірений із кабінетом залишок, формати сум і часу.
// Їх показує сторінка статистики (Stats.swift); тут лише Foundation, щоб це можна було перевіряти окремо від панелі.
import Foundation

/// Залишок, переписаний із кабінету AssemblyAI, і коли.
struct CreditCheck: Equatable {
    let usd: Double
    let at: Date
}

/// «$49.72 credits remaining», «49,72» → 49.72.
func parseUsd(_ s: String) -> Double? {
    guard let r = s.range(of: #"\d+([.,]\d+)?"#, options: .regularExpression) else { return nil }
    return Double(s[r].replacingOccurrences(of: ",", with: "."))
}

/// 49.8 → «$49,80», 50 → «$50», 0.004 → «<$0,01».
func usd(_ v: Double) -> String {
    if v > 0 && v < 0.005 { return "<$0,01" }
    if v == v.rounded() { return "$\(Int(v))" }
    return "$" + String(format: "%.2f", v).replacingOccurrences(of: ".", with: ",")
}

/// 45 → «45 с», 754 → «12 хв», 7980 → «2 год 13 хв».
func spokenTime(_ s: Double) -> String {
    let nb = "\u{00A0}"
    let t = Int(s.rounded())
    if t < 60 { return "\(t)\(nb)с" }
    let m = t / 60
    if m < 60 { return "\(m)\(nb)хв" }
    return m % 60 == 0 ? "\(m / 60)\(nb)год" : "\(m / 60)\(nb)год \(m % 60)\(nb)хв"
}
