import Foundation

// ----- Ответы ядра (JSON) -----

struct RenderItem: Decodable {
    let image: String
    let m: [Double]
}

struct RenderGroup: Decodable {
    let unit: String
    let alpha: Double
    let items: [RenderItem]
}

struct RenderHandle: Decodable {
    let unit: String
    let id: Int
    let x: Double
    let y: Double
    let parent: Int?
    let base: Bool
}

struct RenderFrame: Decodable {
    let w: Double
    let h: Double
    let camera: [Double]
    let bg_color: String?
    let bg_image: String?
    let bg_matrix: [Double]
    let groups: [RenderGroup]
    let handles: [RenderHandle]
    let missing_images: Int
    let missing_items: [String]
}

struct RenderResponse: Decodable {
    let ok: Bool
    let error: String?
    let frame: RenderFrame?
}

struct UnitInfo: Decodable {
    let name: String
    let flipped: Bool
    let scale: Double
    let alpha: Double
    let arrange: Int
}

struct PackItemInfo: Decodable {
    let sname: String
    let fullname: String
    let set: String
}

struct PackInfo: Decodable {
    let name: String
    let human_name: String
    let items: [PackItemInfo]
}

struct EditorState: Decodable {
    let name: String
    let width: Double
    let height: Double
    let interframes: Int
    let frames: Int
    let current: Int
    let units: [UnitInfo]
    let packs: [PackInfo]
    let camera: [Double]
    let can_undo: Bool
    let can_redo: Bool
    let dirty: Bool
}

struct CommandExtra: Decodable {
    let length: Int?
    let key: Int?
    let moved: Bool?
    let done: Bool?
    let unit: String?
}

struct CommandResponse: Decodable {
    let ok: Bool
    let error: String?
    let state: EditorState?
    let extra: CommandExtra?
}

/// Обёртка над сессией редактора из Rust (crates/dc-editor).
final class Editor {
    private var ptr: OpaquePointer?
    private(set) var state: EditorState?

    init(newScene name: String, width: Double = 480, height: Double = 320) {
        ptr = name.withCString { dc_editor_new(width, height, $0) }
        refreshState()
    }

    init?(opening data: Data, name: String) {
        let p: OpaquePointer? = data.withUnsafeBytes { raw -> OpaquePointer? in
            guard let base = raw.bindMemory(to: UInt8.self).baseAddress else { return nil }
            return name.withCString { dc_editor_open(base, data.count, $0) }
        }
        guard let p = p else { return nil }
        ptr = p
        refreshState()
    }

    deinit {
        if let p = ptr { dc_editor_free(p) }
    }

    /// Добавляет пак `.atp`. Возвращает его имя или nil.
    @discardableResult
    func addPack(_ data: Data) -> String? {
        guard let p = ptr else { return nil }
        let r: UnsafeMutablePointer<CChar>? = data.withUnsafeBytes { raw -> UnsafeMutablePointer<CChar>? in
            guard let base = raw.bindMemory(to: UInt8.self).baseAddress else { return nil }
            return dc_editor_add_pack(p, base, data.count)
        }
        guard let r = r else { return nil }
        defer { dc_log_free_string(r) }
        let json = String(cString: r)
        guard let obj = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
              (obj["ok"] as? Bool) == true else { return nil }
        refreshState()
        return obj["name"] as? String
    }

    /// Выполняет команду (см. crates/dc-editor/src/api.rs). Все числа должны быть конечными.
    @discardableResult
    func exec(_ cmd: [String: Any]) -> CommandResponse? {
        guard let p = ptr, JSONSerialization.isValidJSONObject(cmd),
              let data = try? JSONSerialization.data(withJSONObject: cmd),
              let text = String(data: data, encoding: .utf8) else { return nil }
        let r: UnsafeMutablePointer<CChar>? = text.withCString { dc_editor_exec(p, $0) }
        guard let r = r else { return nil }
        defer { dc_log_free_string(r) }
        let json = String(cString: r)
        guard let resp = try? JSONDecoder().decode(CommandResponse.self, from: Data(json.utf8)) else {
            devLog(3, "editor", "Ответ ядра не разобран: \(json.prefix(200))")
            return nil
        }
        if let s = resp.state { state = s }
        return resp
    }

    func refreshState() {
        _ = exec(["op": "state"])
    }

    /// mode 0 — ключевой кадр редактора, 1 — кадр воспроизведения `index`.
    func render(mode: Int32, index: Int32) -> RenderFrame? {
        guard let p = ptr else { return nil }
        guard let r = dc_editor_render(p, mode, index) else { return nil }
        defer { dc_log_free_string(r) }
        let json = String(cString: r)
        guard let resp = try? JSONDecoder().decode(RenderResponse.self, from: Data(json.utf8)) else {
            devLog(3, "editor", "Кадр не разобран: \(json.prefix(200))")
            return nil
        }
        if !resp.ok, let e = resp.error {
            devLog(2, "editor", "Кадр не построен: \(e)")
        }
        return resp.frame
    }

    func imageData(_ id: String) -> Data? {
        guard let p = ptr else { return nil }
        var len: Int = 0
        let raw: UnsafeMutablePointer<UInt8>? = id.withCString { dc_editor_image(p, $0, &len) }
        guard let raw = raw else { return nil }
        defer { dc_bytes_free(raw, len) }
        return Data(bytes: raw, count: len)
    }

    /// Сцена в байтах `.ats`.
    func save() -> Data? {
        guard let p = ptr else { return nil }
        var len: Int = 0
        guard let raw = dc_editor_save(p, &len) else { return nil }
        defer { dc_bytes_free(raw, len) }
        return Data(bytes: raw, count: len)
    }

    var playbackLength: Int {
        exec(["op": "playback_info"])?.extra?.length ?? 0
    }
}
