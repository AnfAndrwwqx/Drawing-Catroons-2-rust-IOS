import SwiftUI

/// Покадровая анимация предмета — экран как `FBFAnimationFragment` в оригинале.
///
/// В оригинале это диалог «АНИМАЦИЯ» с кнопкой «ДИАПАЗОН КАДРОВ a-b», ползунком
/// «Скорость анимации 1…11», галочкой «Чередовать прямой и обратный порядок
/// кадров» и переключателем «АНИМАЦИЯ ВКЛЮЧЕНА / ВЫКЛЮЧЕНА». Данные те же, что
/// пишутся в `animations_v2.txt`: юнит, начало и конец диапазона по кадрам сцены,
/// период (кадров на картинку) и признак чередования.
struct FbfSheet: View {
    let editor: Editor
    let currentFrame: Int
    let frames: Int
    let selectedUnit: String?
    let onDone: () -> Void

    @State private var start: Double = 0
    @State private var end: Double = 0
    /// Положение ползунка скорости 1…11, как в оригинале.
    @State private var speed: Double = 9
    /// «Чередовать прямой и обратный порядок кадров» — это поле `loop`.
    @State private var alternate = false
    @State private var toast: String?
    @Environment(\.dismiss) private var dismiss

    /// Период (кадров на картинку) по положению ползунка: как `getPeriod` в оригинале.
    private var period: Int { 53 - 5 * (Int(speed.rounded()) - 1) }

    private var animation: [String: Any]? {
        guard let selectedUnit else { return nil }
        return editor.fbfList().first { ($0["unitname"] as? String) == selectedUnit }
    }

    private var statesCount: Int {
        guard let selectedUnit else { return 0 }
        let extra = editor.execExtra(["op": "item_states", "unit": selectedUnit]).extra
        return (extra?["states"] as? [Any])?.count ?? 0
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

                Section {
                    Stepper(value: $start, in: 0...Double(max(frames - 1, 0)), step: 1) {
                        Text("ДИАПАЗОН КАДРОВ: с \(Int(start) + 1)-го")
                    }
                    Stepper(value: $end, in: 0...Double(max(frames - 1, 0)), step: 1) {
                        Text("по \(Int(end) + 1)-й кадр")
                    }
                }

                Section {
                    HStack {
                        Text("Скорость анимации")
                        Spacer()
                        Text("\(Int(speed.rounded()))").monospacedDigit().foregroundColor(.secondary)
                    }
                    Slider(value: $speed, in: 1...11, step: 1)
                    Text("\(period) кадров на картинку")
                        .font(Palette.captionFont.swiftUIFont)
                        .foregroundColor(.secondary)
                }

                Section {
                    Toggle("Чередовать прямой и обратный порядок кадров", isOn: $alternate)
                } footer: {
                    Text("Без галочки картинки идут по кругу вперёд: после последней снова первая. С галочкой — вперёд и назад по очереди.")
                        .font(Palette.captionFont.swiftUIFont)
                }

                if let toast {
                    Section { Text(toast).font(Palette.captionFont.swiftUIFont) }
                }

                Section {
                    Button {
                        toggle()
                    } label: {
                        Label(animation == nil ? "АНИМАЦИЯ ВЫКЛЮЧЕНА" : "АНИМАЦИЯ ВКЛЮЧЕНА",
                              systemImage: animation == nil ? "circle" : "checkmark.circle.fill")
                    }
                    .disabled(selectedUnit == nil || statesCount < 2)
                } footer: {
                    if selectedUnit != nil && statesCount < 2 {
                        Text("У этой фигуры нет внутренних кадров — анимировать нечего.")
                            .font(Palette.captionFont.swiftUIFont)
                    }
                }
            }
            .navigationTitle("Анимация")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("ОК") {
                        onDone()
                        dismiss()
                    }
                }
            }
            .task { load() }
        }
    }

    private func load() {
        start = Double(currentFrame)
        end = Double(max(frames - 1, currentFrame))
        if let a = animation {
            start = Double((a["startFrameId"] as? Int) ?? currentFrame)
            end = Double((a["endFrameId"] as? Int) ?? max(frames - 1, currentFrame))
            let p = (a["period"] as? Int) ?? 28
            speed = Double(((53 - p) / 5 + 1).clamped(to: 1...11))
            alternate = (a["loop"] as? Bool) ?? false
        }
    }

    /// Одна кнопка, как в оригинале: нет анимации — включает, есть — выключает.
    private func toggle() {
        guard let unit = selectedUnit else { return }
        if animation != nil {
            let r = editor.exec(["op": "fbf_remove", "unit": unit])
            toast = r?.ok == true ? "Анимация выключена" : (r?.error ?? "ядро не ответило")
            return
        }
        let s = Int(start.rounded())
        let e = Int(end.rounded())
        guard e >= s else {
            toast = "Конец диапазона раньше начала"
            return
        }
        let r = editor.exec(["op": "fbf_set", "unit": unit, "start": s, "end": e,
                             "period": period, "loop": alternate])
        if r?.ok == true {
            toast = "Анимация включена: кадры \(s + 1)–\(e + 1), скорость \(Int(speed.rounded()))"
        } else {
            toast = r?.error ?? "ядро не ответило"
        }
    }
}

private extension Comparable {
    func clamped(to r: ClosedRange<Self>) -> Self {
        min(max(self, r.lowerBound), r.upperBound)
    }
}
