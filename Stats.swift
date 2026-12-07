// Статистика в панелі: скільки записано й сказано, скільки витрачено з безкоштовних $50 і на скільки ще вистачить.
// Балансу AssemblyAI через API не віддає, тож Voice рахує сам за довжиною розпізнаного звуку. Звірили залишок
// з кабінетом — рахунок іде від того числа: так враховано й те, що Voice не бачив (перевірки з командного рядка).
import AppKit
import SwiftUI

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

struct UsageStats {
    static let dayCount = 14

    private(set) var spent = 0.0                                    // від початкових $50
    private(set) var left = freeCreditUsd
    private(set) var audio = 0.0                                    // секунд звуку в розпізнаних диктовках
    private(set) var takes = 0
    private(set) var words = 0
    private(set) var days = [Double](repeating: 0, count: dayCount)  // секунд звуку по днях; останній — сьогодні

    let checkedAt: Date?

    init(_ entries: [Entry], credit: CreditCheck? = nil, now: Date = Date()) {
        let cal = Calendar.current
        let today = cal.startOfDay(for: now)
        var since = 0.0                                              // витрачено після звірки
        for e in entries {
            spent += e.cost
            if let c = credit, e.ts >= c.at { since += e.cost }
            guard e.hasText else { continue }
            takes += 1
            audio += e.audioS
            words += e.words
            let ago = cal.dateComponents([.day], from: cal.startOfDay(for: e.ts), to: today).day ?? Self.dayCount
            if ago >= 0 && ago < Self.dayCount { days[Self.dayCount - 1 - ago] += e.audioS }
        }
        checkedAt = credit?.at
        if let c = credit {
            left = max(0, c.usd - since)
            spent = freeCreditUsd - left
        } else {
            left = max(0, freeCreditUsd - spent)
        }
    }

    var leftShare: Double { left / freeCreditUsd }
    /// Слів за хвилину — коли вже є хоч хвилина звуку.
    var pace: Int? { audio >= 60 ? Int((Double(words) / (audio / 60)).rounded()) : nil }
    var hoursLeft: Int { Int(left / Engine.dictation.pricePerHour) }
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

private let checkFormat: DateFormatter = {
    let f = DateFormatter()
    f.locale = Locale(identifier: "uk_UA")
    f.dateFormat = "d MMM, HH:mm"
    return f
}()

private let dayFormat: DateFormatter = {
    let f = DateFormatter()
    f.locale = Locale(identifier: "uk_UA")
    f.dateFormat = "d MMM"
    return f
}()

// MARK: - Рядок на головній сторінці панелі

struct StatsRow: View {
    let stats: UsageStats
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Статистика і баланс")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundColor(Palette.paper.color.opacity(hover ? 1 : 0.9))
                    Text("≈\u{00A0}\(usd(stats.left)) з \(usd(freeCreditUsd)) · \(spokenTime(stats.audio)) записано")
                        .font(.system(size: 11.5).monospacedDigit())
                        .foregroundColor(Palette.ash.color)
                        .lineLimit(1)
                }
                Spacer(minLength: 8)
                CreditGauge(share: stats.leftShare).frame(width: 44, height: 5)
                Image(systemName: "chevron.right")
                    .font(.system(size: 9.5, weight: .bold))
                    .foregroundColor(Palette.ash.color)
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

// MARK: - Сторінка статистики

struct StatsPage: View {
    let stats: UsageStats
    let openDashboard: () -> Void
    let checkCredit: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            balance
            tiles
            chart
            limits
            HStack(spacing: 8) {
                GhostButton(title: "Кабінет AssemblyAI", icon: "arrow.up.right", height: 30, action: openDashboard)
                GhostButton(title: "Ввести залишок", icon: "pencil", height: 30, action: checkCredit)
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 2)
        .padding(.bottom, 16)
    }

    /// Залишок: велике число, «нитка» розжарення, що вкорочується з витратами, і на скільки ще годин вистачить.
    private var balance: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("ЗАЛИШОК КРЕДИТІВ")
                    .font(.system(size: 10.5, weight: .semibold))
                    .tracking(0.9)
                    .foregroundColor(Palette.ash.color)
                Spacer()
                Text(stats.checkedAt.map { "звірено \(checkFormat.string(from: $0))" } ?? "рахує Voice")
                    .font(.system(size: 10.5))
                    .foregroundColor(Palette.dim.color)
            }
            HStack(alignment: .firstTextBaseline, spacing: 7) {
                Text(usd(stats.left))
                    .font(.system(size: 34, weight: .semibold, design: .rounded).monospacedDigit())
                    .foregroundStyle(LinearGradient(colors: [Palette.filament.color, Palette.amber.color],
                                                    startPoint: .top, endPoint: .bottom))
                    .shadow(color: Palette.amber.color.opacity(0.35), radius: 10)
                Text("з \(usd(freeCreditUsd))")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundColor(Palette.ash.color)
            }
            .padding(.top, 3)
            CreditGauge(share: stats.leftShare).frame(height: 6).padding(.top, 8)
            HStack {
                Text("Витрачено \(usd(stats.spent))")
                Spacer(minLength: 8)
                Text("вистачить на ~\(groupDigits(stats.hoursLeft))\u{00A0}год диктовки")
            }
            .font(.system(size: 11.5).monospacedDigit())
            .foregroundColor(Palette.ash.color)
            .padding(.top, 9)
        }
        .padding(14)
        // Без сяйва-кола в куті: воно виходило за картку (clipShape не обрізає натискання),
        // накривало кнопку повернення в шапці і ковтало кліки.
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.paper.color.opacity(0.04)))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Palette.paper.color.opacity(0.08)))
    }

    private var tiles: some View {
        VStack(spacing: 8) {
            HStack(spacing: 8) {
                StatTile(icon: "waveform", value: spokenTime(stats.audio), label: "записано")
                StatTile(icon: "text.bubble", value: groupDigits(stats.takes),
                         label: uaPlural(stats.takes, "диктовка", "диктовки", "диктовок"))
            }
            HStack(spacing: 8) {
                StatTile(icon: "character.cursor.ibeam", value: groupDigits(stats.words),
                         label: uaPlural(stats.words, "слово", "слова", "слів"))
                StatTile(icon: "speedometer", value: stats.pace.map { String($0) } ?? "—", label: "слів за хвилину")
            }
        }
    }

    /// Хвилини звуку по днях за два тижні; сьогодні світиться яскравіше.
    private var chart: some View {
        let days = stats.days
        let peak = max(days.max() ?? 0, 1)
        let h: CGFloat = 52
        return VStack(alignment: .leading, spacing: 7) {
            HStack(alignment: .firstTextBaseline) {
                Text("Два тижні")
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundColor(Palette.paper.color.opacity(0.9))
                Spacer()
                Text("сьогодні \(spokenTime(days.last ?? 0))")
                    .font(.system(size: 11.5).monospacedDigit())
                    .foregroundColor(Palette.ash.color)
            }
            HStack(alignment: .bottom, spacing: 4) {
                ForEach(days.indices, id: \.self) { i in
                    let v = days[i]
                    let today = i == days.count - 1
                    RoundedRectangle(cornerRadius: 2.5, style: .continuous)
                        .fill(v > 0
                              ? AnyShapeStyle(LinearGradient(colors: today ? [Palette.filament.color, Palette.amber.color]
                                                                           : [Palette.amber.color.opacity(0.8), Palette.ember.color.opacity(0.55)],
                                                             startPoint: .top, endPoint: .bottom))
                              : AnyShapeStyle(Palette.paper.color.opacity(0.08)))
                        .frame(maxWidth: .infinity)
                        .frame(height: v > 0 ? max(4, h * CGFloat(v / peak)) : 3)
                        .shadow(color: today && v > 0 ? Palette.amber.color.opacity(0.55) : .clear, radius: 5)
                        .help("\(dayFormat.string(from: dayDate(i))): \(spokenTime(v))")
                }
            }
            .frame(height: h, alignment: .bottom)
            HStack {
                Text(dayFormat.string(from: dayDate(0)))
                Spacer()
                Text("сьогодні")
            }
            .font(.system(size: 10.5))
            .foregroundColor(Palette.dim.color)
        }
    }

    private func dayDate(_ i: Int) -> Date {
        Calendar.current.date(byAdding: .day, value: i - (UsageStats.dayCount - 1), to: Date()) ?? Date()
    }

    private var limits: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Ліміти")
                .font(.system(size: 12.5, weight: .semibold))
                .foregroundColor(Palette.paper.color.opacity(0.9))
            LimitRow(icon: "gift", text: "\(usd(freeCreditUsd)) дають один раз, вони не згорають")
            LimitRow(icon: "bolt", text: "До 2 хвилин звук іде під час запису, довше — файлом після «стоп»")
            LimitRow(icon: "timer", text: "До 10 хвилин на одну диктовку")
            LimitRow(icon: "tag", text: "Dictation \(usd(Engine.dictation.pricePerHour)) за годину звуку, тиша теж рахується")
        }
    }
}

/// Скільки кредитів лишилось: розжарена нитка на темному жолобі.
struct CreditGauge: View {
    let share: Double

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.paper.color.opacity(0.08))
                Capsule()
                    .fill(LinearGradient(colors: [Palette.ember.color, Palette.amber.color, Palette.filament.color],
                                         startPoint: .leading, endPoint: .trailing))
                    .frame(width: max(g.size.height, g.size.width * CGFloat(clamp01(share))))
                    .shadow(color: Palette.amber.color.opacity(0.6), radius: 4)
            }
        }
    }
}

private struct StatTile: View {
    let icon: String
    let value: String
    let label: String

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Image(systemName: icon)
                .font(.system(size: 11, weight: .semibold))
                .foregroundColor(Palette.amber.color)
                .padding(.bottom, 3)
            Text(value)
                .font(.system(size: 17, weight: .semibold, design: .rounded).monospacedDigit())
                .foregroundColor(Palette.paper.color.opacity(0.95))
                .lineLimit(1)
                .minimumScaleFactor(0.7)
            Text(label)
                .font(.system(size: 11))
                .foregroundColor(Palette.ash.color)
                .lineLimit(1)
        }
        .padding(.horizontal, 11)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.paper.color.opacity(0.045)))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Palette.paper.color.opacity(0.07)))
    }
}

private struct LimitRow: View {
    let icon: String
    let text: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: icon)
                .font(.system(size: 10.5, weight: .semibold))
                .foregroundColor(Palette.amber.color.opacity(0.85))
                .frame(width: 14)
            Text(text)
                .font(.system(size: 11.5))
                .foregroundColor(Palette.paper.color.opacity(0.75))
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}
