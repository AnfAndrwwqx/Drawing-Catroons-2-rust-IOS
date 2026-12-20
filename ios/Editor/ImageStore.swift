import UIKit
import ImageIO

/// Картинки костей: декодируются в фоне и сразу уменьшаются до нужного размера (большие PNG
/// по несколько тысяч пикселей не нужны, если юнит на экране маленький).
///
/// Главное для стабильности: у кэша есть **бюджет памяти** и вытеснение по давности.
/// Раньше каждая картинка кэшировалась навсегда и могла быть до 2048 px (16 МБ на картинку);
/// при переборе объектов память кончалась и система убивала приложение. Теперь:
/// * текстура не больше 1024 px по стороне;
/// * одновременно декодируются не больше двух картинок;
/// * после кадра лишние текстуры вытесняются, пока суммарный объём не влезет в бюджет.
///
/// Все методы вызываются с главного потока; в фоне работает только декодирование.
final class ImageStore {
    struct Entry {
        let image: CGImage
        /// Размер оригинала в пикселях (слой растягивается до него).
        let natural: CGSize
        /// До какой стороны уменьшена текстура (0 — не уменьшалась).
        let maxPixel: Int
        /// Сколько примерно байт занимает текстура.
        let bytes: Int
        var lastUsed: UInt64
    }

    private weak var editor: Editor?
    private var entries: [UInt32: Entry] = [:]
    private var pending: [UInt32: Int] = [:]
    private var failed = Set<UInt32>()
    private var notifyScheduled = false
    private var totalBytes = 0
    private var tick: UInt64 = 0
    /// Идентификаторы, которые понадобились в последнем кадре: их не вытесняем.
    private var usedThisFrame = Set<UInt32>()
    private let queue = DispatchQueue(label: "cartoon.imagedecode", qos: .userInitiated, attributes: .concurrent)
    /// Не больше двух одновременных декодирований: распаковка PNG жрёт много памяти.
    private let decodeGate = DispatchSemaphore(value: 2)

    /// Сколько памяти отдаём под текстуры.
    var budgetBytes = 96 * 1024 * 1024
    /// Максимальная сторона текстуры.
    static let maxSide = 1024

    /// Появились новые картинки: кадр нужно перерисовать.
    var onUpdate: (() -> Void)?

    init(editor: Editor) {
        self.editor = editor
    }

    func reset() {
        entries.removeAll()
        pending.removeAll()
        failed.removeAll()
        usedThisFrame.removeAll()
        totalBytes = 0
    }

    /// Сколько картинок в кэше и сколько мегабайт они занимают.
    var stats: (count: Int, megabytes: Double) {
        (entries.count, Double(totalBytes) / (1024 * 1024))
    }

    /// Ближайший размер текстуры из ряда 64…2048.
    static func bucket(_ px: Int) -> Int {
        var b = 64
        while b < px && b < 2048 { b *= 2 }
        return b
    }

    static func pngSize(_ data: Data) -> CGSize? {
        guard data.count >= 24, data[0] == 0x89, data[1] == 0x50 else { return nil }
        func be(_ o: Int) -> Int {
            (Int(data[o]) << 24) | (Int(data[o + 1]) << 16) | (Int(data[o + 2]) << 8) | Int(data[o + 3])
        }
        return CGSize(width: be(16), height: be(20))
    }

    /// Начался новый кадр: помечаем, что все картинки кадра нужно сохранить.
    func beginFrame() {
        tick &+= 1
        usedThisFrame.removeAll(keepingCapacity: true)
    }

    /// Кадр нарисован: вытесняем то, что не нужно и не влезает в бюджет.
    func endFrame() {
        guard totalBytes > budgetBytes else { return }
        let victims = entries
            .filter { !usedThisFrame.contains($0.key) }
            .sorted { $0.value.lastUsed < $1.value.lastUsed }
        var freed = 0
        for (id, e) in victims {
            guard totalBytes > budgetBytes else { break }
            entries[id] = nil
            totalBytes -= e.bytes
            freed += 1
        }
        if freed > 0 {
            devLog(0, "images", "Кэш картинок: вытеснено \(freed), осталось \(entries.count) (\(Int(Double(totalBytes) / 1048576)) МБ)")
        }
    }

    /// Готовая картинка (может быть меньшего разрешения, чем нужно) или nil, пока она грузится.
    /// `scale` — сколько пикселей экрана приходится на пиксель оригинала.
    func get(_ id: UInt32, scale: CGFloat) -> Entry? {
        tick &+= 1
        usedThisFrame.insert(id)
        if var e = entries[id] {
            e.lastUsed = tick
            entries[id] = e
            let maxDim = max(e.natural.width, e.natural.height)
            // Важно: желаемый размер тоже режем по `maxSide`, иначе для большой картинки
            // условие «нужно больше» не выполнится никогда и она будет декодироваться каждый кадр.
            let want = min(ImageStore.bucket(Int(maxDim * min(max(scale, 0.01), 4))), ImageStore.maxSide)
            if e.maxPixel != 0, e.maxPixel < want, CGFloat(e.maxPixel) < maxDim {
                request(id, wantPixels: want, scale: scale)
            }
            return e
        }
        if pending[id] == nil && !failed.contains(id) {
            request(id, wantPixels: nil, scale: scale)
        }
        return nil
    }

    private func request(_ id: UInt32, wantPixels: Int?, scale: CGFloat) {
        if let p = pending[id], let w = wantPixels, p >= min(w, ImageStore.maxSide) { return }
        guard let data = editor?.imageData(id: id) else {
            failed.insert(id)
            return
        }
        var px = wantPixels ?? 0
        if wantPixels == nil {
            if let size = ImageStore.pngSize(data) {
                px = ImageStore.bucket(Int(max(size.width, size.height) * min(max(scale, 0.01), 4)))
            } else {
                px = 1024
            }
        }
        px = min(px, ImageStore.maxSide)
        pending[id] = px
        let target = px
        let gate = decodeGate
        queue.async { [weak self] in
            gate.wait()
            let decoded = autoreleasepool { ImageStore.decode(data, maxPixel: target) }
            gate.signal()
            DispatchQueue.main.async {
                guard let self = self else { return }
                if self.pending[id] == target { self.pending[id] = nil }
                guard let d = decoded else {
                    self.failed.insert(id)
                    devLog(2, "images", "Картинка \(id) не раскодирована")
                    return
                }
                if let old = self.entries[id], old.maxPixel != 0, old.maxPixel >= target { return }
                let bytes = Int(d.natural.width) * Int(d.natural.height) * 4
                if let old = self.entries[id] { self.totalBytes -= old.bytes }
                self.entries[id] = Entry(image: d.image, natural: d.natural, maxPixel: d.reduced ? target : 0,
                                         bytes: bytes, lastUsed: self.tick)
                self.totalBytes += bytes
                self.scheduleNotify()
            }
        }
    }

    private func scheduleNotify() {
        if notifyScheduled { return }
        notifyScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.notifyScheduled = false
            self.onUpdate?()
        }
    }

    private static func decode(_ data: Data, maxPixel: Int) -> (image: CGImage, natural: CGSize, reduced: Bool)? {
        let srcOpts: [CFString: Any] = [kCGImageSourceShouldCache: false]
        guard let src = CGImageSourceCreateWithData(data as CFData, srcOpts as CFDictionary),
              let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
              let w = props[kCGImagePropertyPixelWidth] as? Int,
              let h = props[kCGImagePropertyPixelHeight] as? Int else { return nil }
        let natural = CGSize(width: w, height: h)
        if max(w, h) <= maxPixel {
            let opts: [CFString: Any] = [kCGImageSourceShouldCacheImmediately: true]
            guard let img = CGImageSourceCreateImageAtIndex(src, 0, opts as CFDictionary) else { return nil }
            return (img, natural, false)
        }
        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixel
        ]
        guard let img = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary) else { return nil }
        return (img, natural, true)
    }
}
