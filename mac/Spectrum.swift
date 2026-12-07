// Спектр голосу для смужки «Спектр»: 28 смуг від 100 Гц до 7 кГц (фільтри-«резонатори», логарифмічний крок).
// Смужка малює з них стрічку-картинку (SpectrumTape у Bar.swift), як спектральний вигляд у звукових редакторах:
// видно інтонацію, гармоніки голосних, шиплячі вгорі.
import Foundation

struct SpectrumAnalyzer {
    static let bands = 28
    static let centers: [Double] = (0..<bands).map { 100 * pow(70, Double($0) / Double(bands - 1)) }
    /// дБ → 0…1 (підібрано на записах юзера; див. Voice --spectrum-calibrate)
    static var floorDB: Float = -55
    static var rangeDB: Float = 36

    private var b0: [Float] = [], a1: [Float] = [], a2: [Float] = []
    private var x1: [Float], x2: [Float], y1: [Float], y2: [Float]
    private let tilt: [Float]

    init(rate: Double = Double(wavRate), q: Double = 5.5) {
        for fc in Self.centers {
            let w0 = 2 * Double.pi * fc / rate, alpha = sin(w0) / (2 * q), a0 = 1 + alpha
            b0.append(Float(alpha / a0))
            a1.append(Float(-2 * cos(w0) / a0))
            a2.append(Float((1 - alpha) / a0))
        }
        x1 = [Float](repeating: 0, count: Self.bands)
        x2 = x1; y1 = x1; y2 = x1
        // мова тихішає з висотою — трохи піднімаємо верх, щоб шиплячі було видно
        tilt = Self.centers.map { Float(4 * log2($0 / 250)) }
    }

    /// Енергія кожної смуги за шматок звуку, дБ (з нахилом).
    mutating func energies(_ p: UnsafeBufferPointer<Int16>) -> [Float] {
        var out = [Float](repeating: 0, count: Self.bands)
        guard p.count > 0 else { return out }
        for b in 0..<Self.bands {
            let k0 = b0[b], k1 = a1[b], k2 = a2[b]
            var sx1 = x1[b], sx2 = x2[b], sy1 = y1[b], sy2 = y2[b], sum: Float = 0
            for s in p {
                let x = Float(s) / 32768
                let y = k0 * (x - sx2) - k1 * sy1 - k2 * sy2
                sx2 = sx1; sx1 = x; sy2 = sy1; sy1 = y
                sum += y * y
            }
            x1[b] = sx1; x2[b] = sx2; y1[b] = sy1; y2[b] = sy2
            out[b] = 10 * log10(sum / Float(p.count) + 1e-12) + tilt[b]
        }
        return out
    }

    /// Те саме, але вже 0…1 для малювання.
    mutating func levels(_ p: UnsafeBufferPointer<Int16>) -> [Float] {
        energies(p).map { min(1, max(0, ($0 - Self.floorDB) / Self.rangeDB)) }
    }
}

// MARK: - Входи для перевірки порту на Rust (rust/spectrum-rs)

/// Енергії смуг (дБ) для звуку, порізаного на шматки по `chunk` відліків: один аналізатор на всі шматки,
/// як у Recorder; результати шматків — підряд, по `SpectrumAnalyzer.bands` на шматок.
func spectrumEnergies(_ samples: [Int16], _ chunk: Int) -> [Float] {
    spectrumChunks(samples, chunk) { an, p in an.energies(p) }
}

/// Те саме для рівнів 0…1 (що бачить смужка).
func spectrumLevels(_ samples: [Int16], _ chunk: Int) -> [Float] {
    spectrumChunks(samples, chunk) { an, p in an.levels(p) }
}

private func spectrumChunks(_ samples: [Int16], _ chunk: Int,
                            _ f: (inout SpectrumAnalyzer, UnsafeBufferPointer<Int16>) -> [Float]) -> [Float] {
    guard chunk > 0 else { return [] }
    var an = SpectrumAnalyzer()
    var out: [Float] = []
    for i in stride(from: 0, to: samples.count, by: chunk) {
        out += samples[i..<min(i + chunk, samples.count)].withUnsafeBufferPointer { f(&an, $0) }
    }
    return out
}
