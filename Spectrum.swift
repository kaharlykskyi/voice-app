// Спектр голосу для смужки «Спектр»: 28 смуг від 100 Гц до 7 кГц (фільтри-«резонатори», логарифмічний крок)
// і стрічка-картинка, де кожен шматок звуку — стовпчик пікселів, яскравість — сила звуку на цій висоті.
// Як спектральний вигляд у звукових редакторах: видно інтонацію, гармоніки голосних, шиплячі вгорі.
import CoreGraphics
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

/// Стрічка спектра: картинка 120 стовпчиків × 28 рядків; новий стовпчик дописується праворуч, решта зсувається.
final class SpectrumTape {
    static let columns = 120
    private let rows = SpectrumAnalyzer.bands
    private var px: [UInt8]
    private var prev: [Float]
    private(set) var lastT = 0.0
    private(set) var period = 0.0213              // середній проміжок між стовпчиками
    private(set) var image: CGImage?

    init() {
        px = [UInt8](repeating: 0, count: Self.columns * SpectrumAnalyzer.bands * 4)
        prev = [Float](repeating: 0, count: SpectrumAnalyzer.bands)
    }

    func reset() {
        for i in px.indices { px[i] = 0 }
        for i in prev.indices { prev[i] = 0 }
        lastT = 0
        image = nil
    }

    func add(_ levels: [Float], at t: Double) {
        if lastT > 0 { period += (min(0.05, max(0.005, t - lastT)) - period) * 0.1 }
        lastT = t
        let w = Self.columns, stride = w * 4
        px.withUnsafeMutableBytes { raw in
            guard let base = raw.baseAddress else { return }
            for r in 0..<rows {
                let row = base.advanced(by: r * stride)
                memmove(row, row.advanced(by: 4), stride - 4)
            }
        }
        for r in 0..<rows {
            let band = rows - 1 - r                                   // угорі — високі частоти
            let v = 0.65 * levels[band] + 0.35 * prev[band]           // легке згладження в часі
            prev[band] = levels[band]
            let (cr, cg, cb, ca) = Self.heat(Double(v))
            let i = r * stride + (w - 1) * 4
            px[i] = UInt8(cr * ca * 255); px[i + 1] = UInt8(cg * ca * 255); px[i + 2] = UInt8(cb * ca * 255); px[i + 3] = UInt8(ca * 255)
        }
        image = makeImage()
    }

    /// Тиша — прозоро; далі жар → бурштин → нитка → майже біле.
    static func heat(_ v: Double) -> (Double, Double, Double, Double) {
        let a = smooth(0.1, 0.45, v)
        let c: RGB
        if v < 0.5 {
            c = Palette.ember
        } else if v < 0.78 {
            c = Palette.ember.mix(Palette.amber, (v - 0.5) / 0.28)
        } else if v < 0.93 {
            c = Palette.amber.mix(Palette.filament, (v - 0.78) / 0.15)
        } else {
            c = Palette.filament.mix(RGB(1, 0.97, 0.92), (v - 0.93) / 0.07)
        }
        return (c.r, c.g, c.b, a)
    }

    private static func smooth(_ e0: Double, _ e1: Double, _ x: Double) -> Double {
        let t = min(1, max(0, (x - e0) / (e1 - e0)))
        return t * t * (3 - 2 * t)
    }

    private func makeImage() -> CGImage? {
        let w = Self.columns
        return px.withUnsafeMutableBytes { raw -> CGImage? in
            guard let ctx = CGContext(data: raw.baseAddress, width: w, height: rows, bitsPerComponent: 8, bytesPerRow: w * 4,
                                      space: CGColorSpaceCreateDeviceRGB(),
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
            return ctx.makeImage()
        }
    }
}
