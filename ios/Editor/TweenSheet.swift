import Foundation
import SwiftUI

/// Экран TWEEN: список авто-твинов сцены и создание нового диапазона.
///
/// Диапазон — это промежуток ключевых кадров, внутри которого предмет (или камера, или фон)
/// переходит от одного состояния к другому по выбранной кривой. Всё считает Rust
/// (`dc-editor`): здесь только список, ползунки и картинка кривой.
struct TweenSheet: View {
    struct Curve: Identifiable {
        let id: String
        let title: String
        /// «частота» у тряски, «обороты» у колеса, nil — поле не нужно.
        let parameter: String?
        let points: [Double]
    }

    struct Item: Identifiable {
        let id: String
        let kind: String
        let unit: String?
        let from: Int
        let to: Int
        let easing: String
        let title: String
        let strength: Double
        let frequency: Double

        var kindTitle: String {
            switch kind {
            case "unit": return unit ?? "предмет"
            case "camera": return "камера"
            default: return "фон"
            }
        }
    }

    let editor: Editor
    let currentFrame: Int
    let selectedUnit: String?
    var onChanged: () -> Void

    init(editor: Editor, currentFrame: Int, selectedUnit: String?, onChanged: @escaping () -> Void) {
        self.editor = editor
        self.currentFrame = currentFrame
        self.selectedUnit = selectedUnit
        self.onChanged = onChanged
    }

    @Environment(\.dismiss) private var dismiss
    @State private var curves: [Curve] = []
    @State private var items: [Item] = []
    @State private var easingName = "NO"
    @State private var strength: Double = 0.5
    @State private var frequency: Double = 6
    @State private var length: Int = 4
    @State private var kind = "unit"
    @State private var message: String?
    @State private var bakeCount = 3

    private var selectedCurve: Curve? {
        curves.first { $0.id == easingName }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Промежуточные кадры") {
                    Stepper("Вставить кадров: \(bakeCount)", value: $bakeCount, in: 1...12)
                    Button("Создать кадры между текущим и следующим") { bake() }
                    Text("Позы считаются по кривой: 1 кадр — 50 %, 2 — 33 % и 66 %, 3 — 25 %, 50 %, 75 %. Исходные кадры не меняются.")
                        .font(.footnote)
                        .foregroundColor(.secondary)
                }

                Section("Новый твин") {
                    Picker("Что анимируем", selection: $kind) {
                        Text("Предмет").tag("unit")
                        Text("Камера").tag("camera")
                        Text("Фон").tag("background")
                    }
                    .pickerStyle(.segmented)

                    HStack {
                        Text("От кадра")
                        Spacer()
                        Text("\(currentFrame)")
                            .foregroundColor(.secondary)
                    }
                    Stepper("Длина: \(length) кадр(ов)", value: $length, in: 1...24)

                    Picker("Кривая", selection: $easingName) {
                        ForEach(curves) { curve in
                            Text(curve.title).tag(curve.id)
                        }
                    }
                    if let curve = selectedCurve, curve.points.count > 1 {
                        CurvePreview(points: curve.points)
                            .frame(height: 40)
                    }
                    slider("Сила", value: $strength, range: 0...1)
                    if let parameter = selectedCurve?.parameter {
                        slider(parameter.capitalized + ": " + String(format: "%.1f", frequency),
                               value: $frequency,
                               range: parameter == "обороты" ? 1...3 : 1...16)
                    }

                    Button(action: create) {
                        Text(kind == "unit" && selectedUnit == nil ? "Выбери предмет на кадре" : "Создать твин")
                    }
                    .disabled(kind == "unit" && selectedUnit == nil)

                    if let message = message {
                        Text(message)
                            .font(.footnote)
                            .foregroundColor(.red)
                    }
                }

                Section("Диапазоны сцены") {
                    if items.isEmpty {
                        Text("Пока нет. Создай первый — он начнётся с текущего кадра.")
                            .font(.footnote)
                            .foregroundColor(.secondary)
                    }
                    ForEach(items) { item in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("\(item.kindTitle) · \(item.from)…\(item.to)")
                                    .font(.subheadline)
                                Text("\(item.title) · сила \(String(format: "%.2f", item.strength))"
                                     + (item.frequency > 0 ? " · \(String(format: "%.1f", item.frequency))" : ""))
                                    .font(.caption)
                                    .foregroundColor(.secondary)
                            }
                            Spacer()
                            Button {
                                remove(item)
                            } label: {
                                Image(systemName: "trash")
                                    .foregroundColor(.red)
                            }
                            .buttonStyle(.borderless)
                        }
                    }
                }
            }
            .navigationTitle("Авто-твины")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Готово") {
                        onChanged()
                        dismiss()
                    }
                }
            }
            .onAppear(perform: reload)
        }
    }

    private func slider(_ title: String, value: Binding<Double>, range: ClosedRange<Double>) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.footnote).foregroundColor(.secondary)
            Slider(value: value, in: range)
        }
    }

    private func reload() {
        if curves.isEmpty, let extra = editor.execExtra(["op": "easing_list"]).extra,
           let raw = extra["easings"] as? [[String: Any]] {
            curves = raw.compactMap { item in
                guard let name = item["name"] as? String else { return nil }
                let points = (item["curve"] as? [NSNumber])?.map { $0.doubleValue } ?? []
                return Curve(id: name,
                             title: item["title"] as? String ?? name,
                             parameter: item["parameter"] as? String,
                             points: points)
            }
        }
        if let extra = editor.execExtra(["op": "tween_list"]).extra,
           let raw = extra["tweens"] as? [[String: Any]] {
            items = raw.compactMap { item in
                guard let kind = item["kind"] as? String,
                      let from = item["from"] as? Int,
                      let to = item["to"] as? Int,
                      let easing = item["easing"] as? String else { return nil }
                return Item(id: "\(kind)|\(item["unit"] as? String ?? "")|\(from)|\(to)",
                            kind: kind,
                            unit: item["unit"] as? String,
                            from: from,
                            to: to,
                            easing: easing,
                            title: item["title"] as? String ?? easing,
                            strength: (item["strength"] as? NSNumber)?.doubleValue ?? 0.5,
                            frequency: (item["frequency"] as? NSNumber)?.doubleValue ?? 0)
            }
        }
    }

    /// Вставляет настоящие промежуточные кадры между текущим и следующим.
    private func bake() {
        let r = editor.execExtra(["op": "insert_inbetweens", "count": bakeCount])
        message = r.ok ? nil : (r.error ?? "не получилось вставить кадры")
        onChanged()
        reload()
    }

    private func create() {
        var cmd: [String: Any] = [
            "op": "tween_set",
            "kind": kind,
            "from": currentFrame,
            "to": currentFrame + length,
            "easing": easingName,
            "strength": strength,
            "frequency": frequency,
        ]
        if kind == "unit" {
            guard let unit = selectedUnit else {
                message = "Сначала выбери предмет на кадре"
                return
            }
            cmd["unit"] = unit
        }
        let r = editor.execExtra(cmd)
        message = r.ok ? nil : (r.error ?? "не получилось создать твин")
        onChanged()
        reload()
    }

    private func remove(_ item: Item) {
        var cmd: [String: Any] = [
            "op": "tween_remove",
            "kind": item.kind,
            "from": item.from,
            "to": item.to,
        ]
        if let unit = item.unit { cmd["unit"] = unit }
        let r = editor.execExtra(cmd)
        message = r.ok ? nil : (r.error ?? "не получилось удалить твин")
        onChanged()
        reload()
    }
}

/// График кривой по точкам из Rust.
struct CurvePreview: View {
    let points: [Double]

    var body: some View {
        GeometryReader { geo in
            Path { path in
                let count = max(points.count - 1, 1)
                for (i, value) in points.enumerated() {
                    let x = geo.size.width * CGFloat(i) / CGFloat(count)
                    let clamped = min(max(value, 0), 1)
                    let y = geo.size.height * (1 - CGFloat(clamped))
                    if i == 0 {
                        path.move(to: CGPoint(x: x, y: y))
                    } else {
                        path.addLine(to: CGPoint(x: x, y: y))
                    }
                }
            }
            .stroke(Color.accentColor, lineWidth: 2)
        }
    }
}
