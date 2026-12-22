import Foundation
import CoreGraphics

// ----- Бинарный кадр из Rust (формат: crates/dc-editor/src/api.rs, encode_frame) -----

struct BinHandle {
    let unit: UInt32
    let id: Int32
    let x: CGFloat
    let y: CGFloat
    let parent: Int32
    let base: Bool
}

struct BinItem {
    let image: UInt32
    let m: CGAffineTransform
}

struct BinGroup {
    let unit: UInt32
    let alpha: CGFloat
    var items: [BinItem]
}

struct BinFrame {
    var width: CGFloat = 480
    var height: CGFloat = 320
    var camera = CGAffineTransform.identity
    var bgMatrix = CGAffineTransform.identity
    var bgARGB: UInt32 = 0xFFFF_FFFF
    /// Картинка фона (`@scene|файл`), если фон не цветом.
    var bgImageId: UInt32 = .max
    var groups: [BinGroup] = []
    var handles: [BinHandle] = []
}

private struct ByteReader {
    let base: UnsafeRawPointer
    let count: Int
    var off = 0
    var ok = true

    init(base: UnsafeRawPointer, count: Int) {
        self.base = base
        self.count = count
    }

    mutating func u32() -> UInt32 {
        guard off + 4 <= count else {
            ok = false
            return 0
        }
        let v = base.loadUnaligned(fromByteOffset: off, as: UInt32.self)
        off += 4
        return UInt32(littleEndian: v)
    }

    mutating func i32() -> Int32 { Int32(bitPattern: u32()) }

    mutating func f32() -> CGFloat {
        let v = Float(bitPattern: u32())
        return v.isFinite ? CGFloat(v) : 0
    }

    mutating func matrix() -> CGAffineTransform {
        let a = f32(), b = f32(), c = f32(), d = f32(), tx = f32(), ty = f32()
        return CGAffineTransform(a: a, b: b, c: c, d: d, tx: tx, ty: ty)
    }
}

func parseBinFrame(_ base: UnsafeRawPointer, _ count: Int) -> BinFrame? {
    var r = ByteReader(base: base, count: count)
    guard r.u32() == 0x3343_4443 else { return nil }
    var f = BinFrame()
    f.width = r.f32()
    f.height = r.f32()
    f.camera = r.matrix()
    f.bgMatrix = r.matrix()
    f.bgARGB = r.u32()
    f.bgImageId = r.u32()
    let groupCount = Int(r.u32())
    guard r.ok, groupCount < 100_000 else { return nil }
    f.groups.reserveCapacity(groupCount)
    for _ in 0..<groupCount {
        let unit = r.u32()
        let alpha = r.f32()
        let n = Int(r.u32())
        guard r.ok, n < 1_000_000 else { return nil }
        var items: [BinItem] = []
        items.reserveCapacity(n)
        for _ in 0..<n {
            let image = r.u32()
            let m = r.matrix()
            items.append(BinItem(image: image, m: m))
        }
        f.groups.append(BinGroup(unit: unit, alpha: alpha, items: items))
    }
    let handleCount = Int(r.u32())
    guard r.ok, handleCount < 1_000_000 else { return nil }
    f.handles.reserveCapacity(handleCount)
    for _ in 0..<handleCount {
        let unit = r.u32()
        let id = r.i32()
        let x = r.f32(), y = r.f32()
        let parent = r.i32()
        let base = r.u32() != 0
        f.handles.append(BinHandle(unit: unit, id: id, x: x, y: y, parent: parent, base: base))
    }
    return r.ok ? f : nil
}

// ----- Ответы-состояния (JSON) -----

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
    /// Автор из `meta.txt`; у паков из сообщества пустой.
    let author: String?
    /// Есть ли в паке `logo.png`.
    let has_logo: Bool?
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
    let can_paste: Bool
    /// Скрыты ли служебные кости (только вид редактора, в файлы не пишется).
    let hide_service_bones: Bool?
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
/// Вызывать только с главного потока: сессия внутри Rust не потокобезопасна.
final class Editor {
    private var ptr: OpaquePointer?
    private(set) var state: EditorState?
    private var unitNameCache: [UInt32: String] = [:]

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

    private func rawExec(_ cmd: [String: Any]) -> String? {
        guard let p = ptr, JSONSerialization.isValidJSONObject(cmd),
              let data = try? JSONSerialization.data(withJSONObject: cmd),
              let text = String(data: data, encoding: .utf8) else { return nil }
        let r: UnsafeMutablePointer<CChar>? = text.withCString { dc_editor_exec(p, $0) }
        guard let r = r else { return nil }
        defer { dc_log_free_string(r) }
        return String(cString: r)
    }

    /// Выполняет команду (см. crates/dc-editor/src/api.rs). Все числа должны быть конечными.
    @discardableResult
    func exec(_ cmd: [String: Any]) -> CommandResponse? {
        guard let json = rawExec(cmd) else { return nil }
        guard let resp = try? JSONDecoder().decode(CommandResponse.self, from: Data(json.utf8)) else {
            devLog(3, "editor", "Ответ ядра не разобран: \(json.prefix(200))")
            return nil
        }
        if let s = resp.state { state = s }
        return resp
    }

    /// Выполняет команду и возвращает поле `extra` как словарь (для «Информации о предмете»).
    func execExtra(_ cmd: [String: Any]) -> (ok: Bool, error: String?, extra: [String: Any]?) {
        guard let json = rawExec(cmd),
              let obj = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] else {
            return (false, "нет ответа от ядра", nil)
        }
        return ((obj["ok"] as? Bool) == true, obj["error"] as? String, obj["extra"] as? [String: Any])
    }

    func refreshState() {
        _ = exec(["op": "state"])
    }

    /// Кадр в бинарном виде. mode 0 — ключевой кадр редактора (с точками), 1 — кадр воспроизведения `index`.
    func renderBin(mode: Int32, index: Int32) -> BinFrame? {
        guard let p = ptr else { return nil }
        var len: Int = 0
        guard let raw = dc_editor_render_bin(p, mode, index, &len) else { return nil }
        defer { dc_bytes_free(raw, len) }
        return parseBinFrame(UnsafeRawPointer(raw), len)
    }

    func unitName(_ id: UInt32) -> String? {
        if let n = unitNameCache[id] { return n }
        guard let p = ptr, let raw = dc_editor_name(p, 1, id) else { return nil }
        defer { dc_log_free_string(raw) }
        let s = String(cString: raw)
        unitNameCache[id] = s
        return s
    }

    /// Покадровые анимации сцены (`animations_v2.txt`).
    func fbfList() -> [[String: Any]] {
        guard let json = rawExec(["op": "fbf_list"]),
              let obj = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
              (obj["ok"] as? Bool) == true else { return [] }
        return obj["extra"] as? [[String: Any]] ?? []
    }

    /// Слои сцены в порядке отрисовки (снизу вверх): панель без выделения.
    func layers(selected: String?) -> [[String: Any]] {
        var cmd: [String: Any] = ["op": "layers"]
        if let selected { cmd["selected"] = selected }
        guard let json = rawExec(cmd),
              let obj = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
              (obj["ok"] as? Bool) == true else { return [] }
        return obj["extra"] as? [[String: Any]] ?? []
    }

    /// Проверяет `.atp` ядром (создаёт временный редактор). nil — пак принят.
    static func validatePack(_ data: Data) -> String? {
        let probe = Editor(newScene: "проверка пака")
        return probe.addPack(data).map { _ in nil } ?? "ядро не приняло .atp"
    }

    /// PNG логотипа пака из `.atp` — для списка «Добавить».
    func packLogo(_ name: String) -> Data? {
        guard let p = ptr else { return nil }
        var len: Int = 0
        guard let raw = name.withCString({ dc_editor_pack_logo(p, $0, &len) }) else { return nil }
        defer { dc_bytes_free(raw, len) }
        return Data(bytes: raw, count: len)
    }

    func imageData(id: UInt32) -> Data? {
        guard let p = ptr else { return nil }
        var len: Int = 0
        guard let raw = dc_editor_image_by_id(p, id, &len) else { return nil }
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
