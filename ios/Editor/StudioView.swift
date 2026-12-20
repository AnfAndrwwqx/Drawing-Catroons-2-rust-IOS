import SwiftUI
import UniformTypeIdentifiers

/// Файлы приложения: сцены и паки лежат в «Документах» (видны в приложении «Файлы»).
enum StudioFiles {
    static var documents: URL {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    }
    static var scenesDir: URL { documents.appendingPathComponent("Scenes", isDirectory: true) }
    static var packsDir: URL { documents.appendingPathComponent("Packs", isDirectory: true) }

    static func ensureDirs() {
        for d in [scenesDir, packsDir] {
            try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        }
    }

    static func list(_ dir: URL, ext: String) -> [URL] {
        let all = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        return all.filter { $0.pathExtension.lowercased() == ext }
            .sorted { $0.lastPathComponent.localizedCaseInsensitiveCompare($1.lastPathComponent) == .orderedAscending }
    }

    static func uniqueSceneURL(base: String) -> URL {
        let safe = base.replacingOccurrences(of: "/", with: "-")
        var url = scenesDir.appendingPathComponent("\(safe).ats")
        var n = 2
        while FileManager.default.fileExists(atPath: url.path) {
            url = scenesDir.appendingPathComponent("\(safe) \(n).ats")
            n += 1
        }
        return url
    }
}

final class OpenScene: Identifiable {
    let id = UUID()
    let editor: Editor
    let url: URL
    init(editor: Editor, url: URL) {
        self.editor = editor
        self.url = url
    }
}

final class StudioStore: ObservableObject {
    @Published var scenes: [URL] = []
    @Published var packs: [URL] = []
    @Published var message: String?

    init() {
        StudioFiles.ensureDirs()
        refresh()
    }

    func refresh() {
        scenes = StudioFiles.list(StudioFiles.scenesDir, ext: "ats")
        packs = StudioFiles.list(StudioFiles.packsDir, ext: "atp")
    }

    /// Редактор со всеми импортированными паками.
    private func attachPacks(_ editor: Editor) {
        for url in packs {
            if let data = try? Data(contentsOf: url) {
                if editor.addPack(data) == nil {
                    devLog(2, "studio", "Пак не принят: \(url.lastPathComponent)")
                }
            }
        }
        editor.refreshState()
    }

    func newScene() -> OpenScene {
        let url = StudioFiles.uniqueSceneURL(base: "Мой мультфильм")
        let editor = Editor(newScene: url.deletingPathExtension().lastPathComponent)
        attachPacks(editor)
        return OpenScene(editor: editor, url: url)
    }

    func open(_ url: URL) -> OpenScene? {
        guard let data = try? Data(contentsOf: url),
              let editor = Editor(opening: data, name: url.deletingPathExtension().lastPathComponent) else {
            message = "Не удалось открыть «\(url.lastPathComponent)». Подробности на вкладке «Дев-лог»."
            devLog(3, "studio", "Сцена не открылась: \(url.lastPathComponent)")
            return nil
        }
        attachPacks(editor)
        return OpenScene(editor: editor, url: url)
    }

    func importFiles(_ urls: [URL]) {
        var scenes = 0, packs = 0, skipped = 0
        for u in urls {
            let ext = u.pathExtension.lowercased()
            let dir: URL
            switch ext {
            case "ats": dir = StudioFiles.scenesDir
            case "atp": dir = StudioFiles.packsDir
            default:
                skipped += 1
                continue
            }
            let dest = dir.appendingPathComponent(u.lastPathComponent)
            do {
                if FileManager.default.fileExists(atPath: dest.path) {
                    try FileManager.default.removeItem(at: dest)
                }
                try FileManager.default.copyItem(at: u, to: dest)
                if ext == "ats" { scenes += 1 } else { packs += 1 }
            } catch {
                skipped += 1
                devLog(3, "studio", "Импорт «\(u.lastPathComponent)» не удался: \(error.localizedDescription)")
            }
        }
        refresh()
        message = "Импортировано: сцен \(scenes), паков \(packs)" + (skipped > 0 ? ", пропущено \(skipped)" : "")
        devLog(1, "studio", message ?? "")
    }

    func delete(_ url: URL) {
        try? FileManager.default.removeItem(at: url)
        refresh()
    }
}

struct DocumentPicker: UIViewControllerRepresentable {
    let onPick: ([URL]) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onPick) }

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [UTType.item], asCopy: true)
        picker.allowsMultipleSelection = true
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}

    final class Coordinator: NSObject, UIDocumentPickerDelegate {
        let onPick: ([URL]) -> Void
        init(_ onPick: @escaping ([URL]) -> Void) { self.onPick = onPick }
        func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
            onPick(urls)
        }
    }
}

struct EditorHost: UIViewControllerRepresentable {
    let scene: OpenScene
    let onClose: () -> Void

    func makeUIViewController(context: Context) -> EditorViewController {
        let vc = EditorViewController(editor: scene.editor, fileURL: scene.url)
        vc.onClose = onClose
        return vc
    }

    func updateUIViewController(_ controller: EditorViewController, context: Context) {}
}

struct StudioView: View {
    @StateObject private var store = StudioStore()
    @State private var opened: OpenScene?
    @State private var showPicker = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Button {
                        opened = store.newScene()
                    } label: {
                        Label("Новая сцена", systemImage: "plus.circle.fill")
                    }
                    Button {
                        showPicker = true
                    } label: {
                        Label("Импорт файлов (.atp, .ats)", systemImage: "square.and.arrow.down")
                    }
                }
                Section("Сцены (\(store.scenes.count))") {
                    if store.scenes.isEmpty {
                        Text("Пока пусто. Создайте сцену или импортируйте .ats.")
                            .foregroundColor(.secondary)
                    }
                    ForEach(store.scenes, id: \.self) { url in
                        Button {
                            opened = store.open(url)
                        } label: {
                            Text(url.deletingPathExtension().lastPathComponent)
                        }
                    }
                    .onDelete { idx in
                        for i in idx { store.delete(store.scenes[i]) }
                    }
                }
                Section("Паки (\(store.packs.count))") {
                    if store.packs.isEmpty {
                        Text("Без паков нельзя добавлять юниты. Импортируйте .atp.")
                            .foregroundColor(.secondary)
                    }
                    ForEach(store.packs, id: \.self) { url in
                        Text(url.deletingPathExtension().lastPathComponent)
                    }
                    .onDelete { idx in
                        for i in idx { store.delete(store.packs[i]) }
                    }
                }
            }
            .navigationTitle("Cartoon Studio")
        }
        .sheet(isPresented: $showPicker) {
            DocumentPicker { urls in
                store.importFiles(urls)
            }
        }
        .fullScreenCover(item: $opened, onDismiss: { store.refresh() }) { scene in
            EditorHost(scene: scene) { opened = nil }
                .ignoresSafeArea()
        }
        .alert("Студия", isPresented: Binding(get: { store.message != nil }, set: { if !$0 { store.message = nil } })) {
            Button("Ок", role: .cancel) {}
        } message: {
            Text(store.message ?? "")
        }
    }
}
