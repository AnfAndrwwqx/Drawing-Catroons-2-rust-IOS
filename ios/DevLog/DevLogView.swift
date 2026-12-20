// Экран «Дев-лог». Показывает все записи журнала ядра, обновляется раз в секунду.

import SwiftUI
import UIKit

struct DevLogEntry: Identifiable, Decodable {
    let id: UInt64
    let t: UInt64
    let level: String
    let source: String
    let message: String

    var timeText: String {
        let d = Date(timeIntervalSince1970: Double(t) / 1000)
        let f = DateFormatter()
        f.dateFormat = "HH:mm:ss.SSS"
        return f.string(from: d)
    }
    var line: String { "\(timeText) [\(level)] \(source): \(message)" }
}

struct DevLogSnapshot: Decodable {
    let dropped: UInt64
    let entries: [DevLogEntry]
}

enum DevLogLevel: UInt8, CaseIterable, Identifiable {
    case debug = 0, info, warn, error
    var id: UInt8 { rawValue }
    var title: String {
        switch self {
        case .debug: return "Всё"
        case .info: return "Инфо+"
        case .warn: return "Важное"
        case .error: return "Ошибки"
        }
    }
}

final class DevLogModel: ObservableObject {
    @Published var entries: [DevLogEntry] = []
    @Published var dropped: UInt64 = 0

    func reload(minLevel: DevLogLevel) {
        guard let p = dc_log_snapshot_json(minLevel.rawValue) else { return }
        defer { dc_log_free_string(p) }
        let data = Data(String(cString: p).utf8)
        if let snap = try? JSONDecoder().decode(DevLogSnapshot.self, from: data) {
            entries = snap.entries
            dropped = snap.dropped
        }
    }

    func clear() {
        dc_log_clear()
        entries = []
        dropped = 0
    }
}

struct DevLogView: View {
    @StateObject private var model = DevLogModel()
    @State private var level: DevLogLevel = .debug
    @State private var search = ""
    @State private var autoScroll = true
    @State private var logKB = 0
    @State private var crashKB = 0
    private let timer = Timer.publish(every: 1, on: .main, in: .common).autoconnect()

    private var shown: [DevLogEntry] {
        let q = search.trimmingCharacters(in: .whitespaces).lowercased()
        if q.isEmpty { return model.entries }
        return model.entries.filter { $0.line.lowercased().contains(q) }
    }

    private func color(_ level: String) -> Color {
        switch level {
        case "ERROR": return Color(red: 0.91, green: 0.36, blue: 0.39)
        case "WARN": return Color(red: 1.0, green: 0.57, blue: 0.18)
        case "DEBUG": return Color(red: 0.64, green: 0.67, blue: 0.71)
        default: return Color(red: 0.95, green: 0.96, blue: 0.97)
        }
    }

    var body: some View {
        VStack(spacing: 8) {
            Picker("Уровень", selection: $level) {
                ForEach(DevLogLevel.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)

            TextField("Поиск по журналу", text: $search)
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)

            if model.dropped > 0 {
                Text("Старые записи вытеснены: \(model.dropped)")
                    .font(.caption).foregroundColor(.secondary)
            }

            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 4) {
                        ForEach(shown) { e in
                            Text(e.line)
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundColor(color(e.level))
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .id(e.id)
                        }
                    }
                }
                .onChange(of: shown.last?.id) { last in
                    if autoScroll, let last = last { proxy.scrollTo(last, anchor: .bottom) }
                }
            }

            HStack {
                Toggle("Прокрутка вниз", isOn: $autoScroll).font(.caption)
                Spacer()
                Button("Копировать") {
                    UIPasteboard.general.string = shown.map { $0.line }.joined(separator: "\n")
                }
                ShareLink(item: shown.map { $0.line }.joined(separator: "\n")) {
                    Text("Поделиться")
                }
                Button("Очистить", role: .destructive) { model.clear() }
            }

            // Файлы журнала лежат в «Документах/DevLog»: их видно в приложении «Файлы»
            // и можно отправить разработчику прямо отсюда.
            HStack(spacing: 12) {
                Text("app.log \(logKB) КБ")
                    .font(.caption2).foregroundColor(.secondary)
                ShareLink(item: Diagnostics.logURL) {
                    Text("Файл журнала").font(.caption2)
                }
                if crashKB > 0 {
                    Text("crash.log \(crashKB) КБ")
                        .font(.caption2).foregroundColor(Color(red: 0.91, green: 0.36, blue: 0.39))
                    ShareLink(item: Diagnostics.crashURL) {
                        Text("Аварии").font(.caption2)
                    }
                }
                Spacer()
            }
        }
        .padding()
        .background(Color(red: 0.098, green: 0.11, blue: 0.133))
        .onAppear {
            model.reload(minLevel: level)
            let sizes = Diagnostics.fileSizes()
            logKB = sizes.log
            crashKB = sizes.crash
        }
        .onReceive(timer) { _ in
            model.reload(minLevel: level)
            let sizes = Diagnostics.fileSizes()
            logKB = sizes.log
            crashKB = sizes.crash
        }
        .onChange(of: level) { model.reload(minLevel: $0) }
    }
}
