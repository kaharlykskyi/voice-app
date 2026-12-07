// Розділ «Звуки» вікна налаштувань: кожен набір — рядок, як пресет у студійному синтезаторі. Чотири «пади»
// під назвою (старт, стоп, помилка, скасування) — натиснув і почув; пад світиться, поки звучить.
// Клік по рядку — обрати набір (і одразу почути старт і стоп). Угорі — гучність.
// Клавіші (їх ловить SettingsWindowController): ↑↓ — попередній/наступний набір (одразу звучить),
// пробіл — послухати ще раз, Esc — закрити вікно.
import AppKit
import SwiftUI

final class SoundLab: ObservableObject {
    @Published private(set) var selected: SoundSet
    @Published var volume: Double
    @Published private(set) var playing: String?          // «warm.start»
    var audition: (SoundSet, Cue) -> Double = { _, _ in 0 }
    var onChoose: (SoundSet) -> Void = { _ in }
    var onVolume: (Double) -> Void = { _ in }
    var onVolumeEnd: () -> Void = {}
    private var clearWork: DispatchWorkItem?
    private var stopWork: DispatchWorkItem?

    init(selected: SoundSet, volume: Double) {
        self.selected = selected
        self.volume = volume
    }

    static func key(_ s: SoundSet, _ c: Cue) -> String { s.rawValue + "." + c.rawValue }

    func play(_ s: SoundSet, _ c: Cue) {
        let d = audition(s, c)
        let k = Self.key(s, c)
        clearWork?.cancel()
        playing = d > 0 ? k : nil
        let w = DispatchWorkItem { [weak self] in
            if self?.playing == k { self?.playing = nil }
        }
        clearWork = w
        DispatchQueue.main.asyncAfter(deadline: .now() + max(0.3, min(d, 1.1)), execute: w)
    }

    /// Обрати набір і одразу почути: старт, за мить стоп.
    func choose(_ s: SoundSet) {
        stopWork?.cancel()
        selected = s
        onChoose(s)
        guard s != .off else { return }
        play(s, .start)
        let w = DispatchWorkItem { [weak self] in
            guard let self, self.selected == s else { return }
            self.play(s, .stop)
        }
        stopWork = w
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.75, execute: w)
    }

    func step(_ d: Int) {
        let all = SoundSet.allCases
        let i = all.firstIndex(of: selected) ?? 0
        choose(all[min(all.count - 1, max(0, i + d))])
    }
}

/// Розділ «Звуки» у вікні налаштувань: пояснення, гучність, список наборів і підказка клавіш.
struct SoundsSection: View {
    @ObservedObject var lab: SoundLab
    var snapshot = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(T("Натисни на звук, щоб послухати."))
                .font(.system(size: 12.5))
                .foregroundColor(Palette.ash.color)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 480, alignment: .leading)
                .padding(.horizontal, 32)
            volume
                .padding(.horizontal, 32)
                .padding(.top, 16)
                .padding(.bottom, 12)
            if snapshot {
                Color.clear
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .overlay(alignment: .top) { list }
                    .clipped()
            } else {
                ScrollViewReader { proxy in
                    ScrollView { list.padding(.bottom, 12) }
                        .onChange(of: lab.selected) { s in
                            withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(s, anchor: nil) }
                        }
                }
            }
            keys
        }
    }

    private var volume: some View {
        HStack(spacing: 10) {
            Text(T("Гучність")).font(.system(size: 12.5, weight: .semibold)).foregroundColor(Palette.paper.color.opacity(0.9))
                .padding(.trailing, 4)
            Image(systemName: "speaker.fill").font(.system(size: 11)).foregroundColor(Palette.ash.color)
            WarmSlider(value: Binding(get: { lab.volume }, set: { v in lab.volume = v; lab.onVolume(v) }),
                       onEnd: { lab.onVolumeEnd() })
                .frame(width: 180)
            Text("\(Int((lab.volume * 100).rounded()))%")
                .font(.system(size: 12, weight: .medium).monospacedDigit())
                .foregroundColor(Palette.paper.color.opacity(0.85))
                .frame(width: 38, alignment: .trailing)
            Spacer(minLength: 0)
        }
    }

    private var list: some View {
        VStack(spacing: 4) {
            ForEach(SoundSet.allCases, id: \.self) { s in
                SetRow(set: s, lab: lab).id(s)
            }
        }
        .padding(.horizontal, 18)
    }

    private var keys: some View {
        HStack(spacing: 16) {
            HStack(spacing: 7) { KeyCap(text: "↑↓"); Text(T("інший набір")) }
            HStack(spacing: 7) { KeyCap(text: T("пробіл")); Text(T("послухати ще раз")) }
            HStack(spacing: 7) { KeyCap(text: "Esc"); Text(T("закрити")) }
            Spacer(minLength: 0)
        }
        .font(.system(size: 11.5))
        .foregroundColor(Palette.ash.color)
        .lineLimit(1)
        .padding(.horizontal, 32)
        .padding(.vertical, 12)
        .overlay(alignment: .top) { Rectangle().fill(Palette.paper.color.opacity(0.06)).frame(height: 1) }
    }
}

private struct SetRow: View {
    let set: SoundSet
    @ObservedObject var lab: SoundLab
    @State private var hover = false

    private var selected: Bool { lab.selected == set }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(spacing: 12) {
                node
                HStack(alignment: .firstTextBaseline, spacing: 9) {
                    Text(T(set.title))
                        .font(.system(size: 16, weight: .semibold, design: .serif))
                        .foregroundColor(Palette.paper.color)
                        .lineLimit(1)
                        .fixedSize()
                    Text(T(set.note))
                        .font(.system(size: 12))
                        .foregroundColor(Palette.ash.color)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
                Spacer(minLength: 8)
                choose.frame(minWidth: 92, alignment: .trailing).fixedSize()
            }
            if set != .off {
                HStack(spacing: 6) {
                    ForEach(Cue.allCases, id: \.self) { c in
                        Pad(cue: c, playing: lab.playing == SoundLab.key(set, c)) { lab.play(set, c) }
                    }
                }
                .fixedSize()
                .padding(.leading, 26)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
        .background {
            if selected {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(LinearGradient(colors: [Palette.amber.color.opacity(0.16), Palette.amber.color.opacity(0.04)],
                                         startPoint: .leading, endPoint: .trailing))
                    .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Palette.amber.color.opacity(0.25)))
            } else if hover {
                RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Palette.paper.color.opacity(0.035))
            }
        }
        .contentShape(Rectangle())
        .onTapGesture { lab.choose(set) }
        .onHover { hover = $0 }
    }

    @ViewBuilder private var node: some View {
        if selected {
            Circle().fill(Palette.amber.color).frame(width: 11, height: 11)
                .shadow(color: Palette.amber.color.opacity(0.8), radius: 6)
                .frame(width: 14)
        } else {
            Circle().strokeBorder(Palette.dim.color, lineWidth: 1.6).frame(width: 11, height: 11).frame(width: 14)
        }
    }

    @ViewBuilder private var choose: some View {
        if selected {
            HStack(spacing: 5) {
                Image(systemName: "checkmark").font(.system(size: 11, weight: .bold))
                Text(T("Обрано")).font(.system(size: 12.5, weight: .semibold))
            }
            .foregroundColor(Palette.amber.color)
        } else {
            Button { lab.choose(set) } label: {
                Text(T("Обрати"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundColor(Palette.paper.color.opacity(hover ? 1 : 0.8))
                    .padding(.horizontal, 14)
                    .frame(height: 28)
                    .background(Capsule().fill(Palette.paper.color.opacity(hover ? 0.11 : 0.06)))
                    .overlay(Capsule().strokeBorder(Palette.paper.color.opacity(0.08)))
                    .contentShape(Capsule())
            }
            .buttonStyle(.plain)
        }
    }
}

/// Пад одного звуку: натиснув — звучить; поки звучить — світиться бурштином і «грає» стовпчиками.
private struct Pad: View {
    let cue: Cue
    let playing: Bool
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if playing {
                    MiniMeter().frame(width: 10, height: 10)
                } else {
                    Image(systemName: "play.fill").font(.system(size: 8.5, weight: .bold)).frame(width: 10)
                }
                Text(T(cue.title)).font(.system(size: 12, weight: .semibold))
            }
            .foregroundColor(playing ? Palette.smoke.color : Palette.paper.color.opacity(hover ? 1 : 0.82))
            .padding(.horizontal, 11)
            .frame(height: 28)
            .background(
                Capsule().fill(playing
                    ? AnyShapeStyle(LinearGradient(colors: [Palette.filament.color, Palette.amber.color], startPoint: .top, endPoint: .bottom))
                    : AnyShapeStyle(Palette.paper.color.opacity(hover ? 0.11 : 0.06)))
            )
            .overlay(Capsule().strokeBorder(Palette.paper.color.opacity(playing ? 0 : 0.08)))
            .shadow(color: Palette.amber.color.opacity(playing ? 0.5 : 0), radius: 10)
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .help(T("Послухати: {0}", T(cue.title).lowercased()))
        .onHover { hover = $0 }
    }
}

private struct MiniMeter: View {
    var body: some View {
        TimelineView(.animation) { tl in
            let t = tl.date.timeIntervalSinceReferenceDate
            HStack(alignment: .center, spacing: 1.5) {
                ForEach(0..<3, id: \.self) { i in
                    Capsule()
                        .fill(Palette.smoke.color)
                        .frame(width: 2, height: 3 + 7 * CGFloat(0.5 + 0.5 * sin(t * 14 - Double(i) * 1.1)))
                }
            }
        }
    }
}

/// Повзунок у кольорах Voice (власний — щоб виглядав як решта вікна й малювався в PNG).
struct WarmSlider: View {
    @Binding var value: Double
    var onEnd: () -> Void = {}

    var body: some View {
        GeometryReader { g in
            let w = max(1, g.size.width)
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.paper.color.opacity(0.1)).frame(height: 4)
                Capsule()
                    .fill(LinearGradient(colors: [Palette.ember.color, Palette.amber.color, Palette.filament.color],
                                         startPoint: .leading, endPoint: .trailing))
                    .frame(width: max(4, w * value), height: 4)
                Circle()
                    .fill(Palette.paper.color)
                    .frame(width: 14, height: 14)
                    .shadow(color: .black.opacity(0.4), radius: 3, x: 0, y: 1)
                    .offset(x: w * value - 7)
            }
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { d in value = clamp01(Double(d.location.x / w)) }
                .onEnded { _ in onEnd() })
        }
        .frame(height: 20)
    }
}
