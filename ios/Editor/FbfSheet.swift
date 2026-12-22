import SwiftUI

/// Покадровая анимация предмета — как `FBFAnimationFragment` в оригинале.
///
/// У юнита задаётся диапазон кадров сцены, период (через сколько кадров
/// меняется внутренняя картинка предмета, 1–20) и повтор. Картинки идут
/// только вперёд: без повтора анимация замирает на последней.
struct FbfSheet: View {
    let editor: Editor
    let currentFrame: Int
    let frames: Int
    let selectedUnit: String?
    let onDone: () -> Void

    @State private var start: Double = 0
    @State private var end: Double = 0
    @State private var period: Double = 3
    @State private var loop = true
    @State private var existing: [[String: Any]] = []
    @State private var toast: String?
    @Environment(\.dismiss) private var dismiss

    private var unitAnimation: [String: Any]? {
        guard let selectedUnit else { return nil }
        return existing.first { ($0["unitname"] as? String) == selectedUnit }
    }

    private var hasPictures: Bool {
        // Покадровая анимация имеет смысл только у предмета с несколькими
        // внутренними картинками — иначе менять нечего.
        guard let selectedUnit else { return false }
        let r = editor.execExtra(["op": "item_states", "unit": selectedUnit])
        return ((r.extra?["states"] as? [Any])?.count ?? 0) > 1
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    if let u = selectedUnit {
                        Text(u).font(Palette.titleFont.swiftUIFont)
                    } else {
                        Text("Выберите фигуру на холсте").foregroundColor(.secondary)
                    }
                }

                Section("Диапазон кадров") {
                    Stepper(value: $start, in: 0...Double(max(frames - 1, 0)), step: 1) {
                        Text("С \(Int(start) + 1)-го кадра")
                    }
                    Stepper(value: $end, in: 0...Double(max(frames - 1, 0)), step: 1) {
                        Text("По \(Int(end) + 1)-й кадр")
                    }
                }

                Section("Скорость") {
                    HStack {
                        Text("Кадров на картинку")
                        Spacer()
                        Text("\(Int(period))").monospacedDigit().foregroundColor(.secondary)
                    }
                    Slider(value: $period, in: 1...20, step: 1)
                }

                Section {
                    Toggle("Повторять по кругу", isOn: $loop)
                } footer: {
                    Text("Без повтора анимация доходит до последней картинки и остаётся на ней. Обратно кадры не идут.")
                        .font(Palette.captionFont.swiftUIFont)
                }

                if let toast {
                    Section { Text(toast).font(Palette.captionFont.swiftUIFont) }
                }

                Section {
                    Button {
                        apply()
                    } label: {
                        Label("Включить анимацию", systemImage: "play.circle")
                    }
                    .disabled(selectedUnit == nil || !hasPictures)

                    if unitAnimation != nil {
                        Button(role: .destructive) {
                            remove()
                        } label: {
                            Label("Убрать анимацию", systemImage: "trash")
                        }
                    }
                } footer: {
                    if selectedUnit != nil && !hasPictures {
                        Text("У этой фигуры нет внутренних кадров — менять нечего.")
                            .font(Palette.captionFont.swiftUIFont)
                    }
                }
            }
            .navigationTitle("Кадры предмета")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Готово") {
                        onDone()
                        dismiss()
                    }
                }
            }
            .task { load() }
        }
    }

    private func load() {
        existing = editor.fbfList()
        start = Double(currentFrame)
        end = Double(max(frames - 1, currentFrame))
        if let a = unitAnimation {
            start = Double((a["startFrameId"] as? Int) ?? currentFrame)
            end = Double((a["endFrameId"] as? Int) ?? max(frames - 1, currentFrame))
            period = Double((a["period"] as? Int) ?? 3)
            loop = (a["loop"] as? Bool) ?? true
        }
    }

    private func apply() {
        guard let unit = selectedUnit else { return }
        let s = Int(start.rounded())
        let e = Int(end.rounded())
        guard e >= s else {
            toast = "Конец диапазона раньше начала"
            return
        }
        let r = editor.exec(["op": "fbf_set", "unit": unit, "start": s, "end": e,
                             "period": Int(period.rounded()), "loop": loop])
        if r?.ok == true {
            toast = "Анимация включена: кадры \(s + 1)–\(e + 1), период \(Int(period))"
            existing = editor.fbfList()
        } else {
            toast = r?.error ?? "ядро не ответило"
        }
    }

    private func remove() {
        guard let unit = selectedUnit else { return }
        let r = editor.exec(["op": "fbf_remove", "unit": unit])
        toast = r?.ok == true ? "Анимация убрана" : (r?.error ?? "ядро не ответило")
        existing = editor.fbfList()
    }
}
