// Програвання звуків Voice: синтезовані WAV (Sounds.swift) — через AVAudioPlayer,
// набір «Системні macOS» — через NSSound.
import AppKit
import AVFoundation

final class Sounds {
    private(set) var set: SoundSet = .warm
    var volume: Double = 0.8 { didSet { applyVolume() } }
    private var players: [Cue: AVAudioPlayer] = [:]
    private var system: [Cue: NSSound] = [:]
    private var auditionPlayer: AVAudioPlayer?
    private var auditionSound: NSSound?
    private var cache: [String: Data] = [:]
    private var previewWork: DispatchWorkItem?
    private static let systemNames: [Cue: String] = [.start: "Tink", .stop: "Pop", .error: "Basso", .cancel: "Purr"]

    init(set: SoundSet, volume: Double) {
        self.volume = volume
        use(set)
    }

    func use(_ s: SoundSet) {
        set = s
        players = [:]
        system = [:]
        switch s {
        case .off:
            break
        case .system:
            for (c, n) in Self.systemNames {
                if let snd = NSSound(named: NSSound.Name(n)) { system[c] = snd }
            }
        default:
            for c in Cue.allCases {
                guard let p = try? AVAudioPlayer(data: data(c, s), fileTypeHint: AVFileType.wav.rawValue) else { continue }
                p.prepareToPlay()
                players[c] = p
            }
        }
        applyVolume()
    }

    private func applyVolume() {
        players.values.forEach { $0.volume = Float(0.8 * volume) }
        system.values.forEach { $0.volume = Float(0.6 * volume) }
    }

    func play(_ c: Cue) {
        if let p = players[c] {
            p.stop()
            p.currentTime = 0
            p.play()
        } else if let snd = system[c] {
            snd.stop()
            snd.play()
        }
    }

    /// Почути будь-який звук будь-якого набору (для вікна «Звуки»). Повертає тривалість.
    @discardableResult
    func audition(_ s: SoundSet, _ c: Cue) -> Double {
        auditionPlayer?.stop()
        auditionSound?.stop()
        switch s {
        case .off:
            return 0
        case .system:
            guard let name = Self.systemNames[c], let snd = NSSound(named: NSSound.Name(name)) else { return 0 }
            snd.volume = Float(0.6 * volume)
            snd.play()
            auditionSound = snd
            return snd.duration
        default:
            guard let p = try? AVAudioPlayer(data: data(c, s), fileTypeHint: AVFileType.wav.rawValue) else { return 0 }
            p.volume = Float(0.8 * volume)
            p.play()
            auditionPlayer = p
            return p.duration
        }
    }

    /// Показати набір: старт, за мить — стоп.
    func preview(_ s: SoundSet? = nil) {
        previewWork?.cancel()
        let target = s ?? set
        audition(target, .start)
        let w = DispatchWorkItem { [weak self] in self?.audition(target, .stop) }
        previewWork = w
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.75, execute: w)
    }

    private func data(_ c: Cue, _ s: SoundSet) -> Data {
        let key = s.rawValue + "." + c.rawValue
        if let d = cache[key] { return d }
        let d = Self.wav(c, s)
        cache[key] = d
        return d
    }

    /// WAV звуку (синтез — у Sounds.swift).
    static func wav(_ c: Cue, _ s: SoundSet) -> Data { s.wav(c) }
}
