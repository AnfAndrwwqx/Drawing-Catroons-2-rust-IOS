import UIKit

enum EditMode {
    /// Правка поз: видна вся сцена, точки скелета, рамка камеры.
    case pose
    /// Правка камеры: видно то, что видит камера; жесты двигают, масштабируют и вращают картинку.
    case camera
}

protocol SceneCanvasDelegate: AnyObject {
    /// Сцена изменилась (перетащили точку, подвинули камеру).
    func canvasDidEdit()
    func canvasSelectionChanged(_ unit: String?)
    func canvasPlaybackFrame(key: Int)
    func canvasPlaybackStopped()
    /// Долгое нажатие на кость предмета.
    func canvasLongPress(unit: String)
}

private final class ItemLayer {
    let layer = CALayer()
    var imageId: UInt32 = UInt32.max
    var lod = -1

    init() {
        layer.anchorPoint = .zero
        layer.position = .zero
        layer.magnificationFilter = .linear
        layer.minificationFilter = .linear
    }
}

private final class GroupLayer {
    let layer = CALayer()
    var items: [ItemLayer] = []

    init() {
        layer.anchorPoint = .zero
        layer.position = .zero
    }
}

/// Рисует точки скелета, рамку камеры и границу сцены поверх слоёв с картинками.
private final class OverlayView: UIView {
    var frameData: BinFrame?
    var viewMatrix = CGAffineTransform.identity
    var selectedUnit: String?
    var showHandles = true
    /// Рамка камеры (пунктир) видна только в правке позы.
    var showCameraRect = true
    var nameOf: ((UInt32) -> String?)?

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        isUserInteractionEnabled = false
        contentMode = .redraw
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    private var scale: CGFloat {
        let s = sqrt(viewMatrix.a * viewMatrix.a + viewMatrix.b * viewMatrix.b)
        return s > 0.0001 ? s : 1
    }

    override func draw(_ rect: CGRect) {
        guard let ctx = UIGraphicsGetCurrentContext(), let f = frameData else { return }
        ctx.saveGState()
        ctx.concatenate(viewMatrix)
        let sceneRect = CGRect(x: 0, y: 0, width: f.width, height: f.height)
        ctx.setStrokeColor(UIColor(red: 0.16, green: 0.77, blue: 0.9, alpha: 1).cgColor)
        ctx.setLineWidth(2 / scale)
        ctx.stroke(sceneRect)
        if showCameraRect { drawCameraRect(ctx, f) }
        if showHandles { drawHandles(ctx, f) }
        ctx.restoreGState()
    }

    private func drawCameraRect(_ ctx: CGContext, _ f: BinFrame) {
        let inv = f.camera.inverted()
        let corners = [CGPoint(x: 0, y: 0), CGPoint(x: f.width, y: 0), CGPoint(x: f.width, y: f.height), CGPoint(x: 0, y: f.height)]
            .map { $0.applying(inv) }
        ctx.setStrokeColor(UIColor.systemOrange.cgColor)
        ctx.setLineWidth(2 / scale)
        ctx.setLineDash(phase: 0, lengths: [8 / scale, 5 / scale])
        ctx.beginPath()
        ctx.move(to: corners[0])
        for c in corners.dropFirst() { ctx.addLine(to: c) }
        ctx.closePath()
        ctx.strokePath()
        ctx.setLineDash(phase: 0, lengths: [])
    }

    private func drawHandles(_ ctx: CGContext, _ f: BinFrame) {
        let r = 7 / scale
        var byUnit: [UInt32: [BinHandle]] = [:]
        for h in f.handles { byUnit[h.unit, default: []].append(h) }
        for (unitId, hs) in byUnit {
            let selected = selectedUnit != nil && nameOf?(unitId) == selectedUnit
            let alpha: CGFloat = (selectedUnit == nil || selected) ? 1 : 0.3
            var pos: [Int32: CGPoint] = [:]
            for h in hs { pos[h.id] = CGPoint(x: h.x, y: h.y) }
            ctx.setLineWidth((selected ? 2.5 : 1.5) / scale)
            ctx.setStrokeColor(UIColor.systemTeal.withAlphaComponent(alpha).cgColor)
            for h in hs where h.parent >= 0 {
                if let a = pos[h.parent], let b = pos[h.id] {
                    ctx.beginPath()
                    ctx.move(to: a)
                    ctx.addLine(to: b)
                    ctx.strokePath()
                }
            }
            for h in hs {
                let c = CGPoint(x: h.x, y: h.y)
                let fill: UIColor = h.base ? .systemGreen : (selected ? .systemYellow : .white)
                ctx.setFillColor(fill.withAlphaComponent(alpha).cgColor)
                let rr = selected ? r : r * 0.7
                ctx.fillEllipse(in: CGRect(x: c.x - rr, y: c.y - rr, width: rr * 2, height: rr * 2))
            }
        }
    }
}

/// Холст редактора. Картинки лежат на слоях Core Animation, поэтому сдвиг, масштаб и воспроизведение
/// считает видеокарта: на каждом кадре меняются только матрицы слоёв. Жесты (одним и двумя пальцами,
/// щипок, поворот) работают одновременно друг с другом и с кнопками панелей: кнопки — отдельные вью.
final class SceneCanvasView: UIView, UIGestureRecognizerDelegate {
    weak var delegate: SceneCanvasDelegate?
    var editor: Editor? {
        didSet {
            store = editor.map { ImageStore(editor: $0) }
            store?.onUpdate = { [weak self] in self?.reapply() }
            groupLayers.forEach { $0.layer.removeFromSuperlayer() }
            groupLayers.removeAll()
            lastFrame = nil
            fitted = false
            overlay.nameOf = { [weak self] id in self?.editor?.unitName(id) }
            reload()
        }
    }
    var mode: EditMode = .pose {
        didSet {
            fitted = false
            reload()
            fitScene()
            refreshOverlay()
        }
    }
    private(set) var selectedUnit: String?
    private(set) var isPlaying = false

    private let worldLayer = CALayer()
    /// Кадр камеры: прямоугольник сцены, за который ничего не видно.
    private let cameraClip = CALayer()
    /// То, что видит камера: сюда входит и фон, и юниты.
    private let cameraContent = CALayer()
    private let bgLayer = CALayer()
    private let contentLayer = CALayer()
    private let overlay = OverlayView()
    private var groupLayers: [GroupLayer] = []
    private var store: ImageStore?
    private var lastFrame: BinFrame?

    private var viewMatrix = CGAffineTransform.identity
    private var fitted = false
    private var bgImageId: UInt32 = .max
    private var bgMaxPixel = -1

    private var drag: (unit: String, id: Int, offset: CGPoint)?
    private var lastPan = CGPoint.zero
    private var lastScale: CGFloat = 1
    private var lastRotation: CGFloat = 0
    private var cameraEditing = false

    private var link: CADisplayLink?
    private var playStart: CFTimeInterval = 0
    private var playLength = 0
    private var lastIndex = -1
    private var interframes = 24
    /// Частота воспроизведения из оригинала (SceneConfig.FPS).
    private let fps: Double = 60

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = UIColor(red: 0.23, green: 0.24, blue: 0.29, alpha: 1)
        isMultipleTouchEnabled = true
        clipsToBounds = true

        for l in [worldLayer, cameraClip, cameraContent, bgLayer, contentLayer] {
            l.anchorPoint = .zero
            l.position = .zero
        }
        layer.addSublayer(worldLayer)
        worldLayer.addSublayer(cameraClip)
        cameraClip.addSublayer(cameraContent)
        cameraContent.addSublayer(bgLayer)
        cameraContent.addSublayer(contentLayer)
        // Обрезка по кадру камеры включается только в предпросмотре («камера» и
        // воспроизведение), см. `apply()`. В обычном редактировании сцена видна
        // целиком — иначе край кадра выглядит как серая область без содержимого.
        cameraClip.masksToBounds = false

        overlay.translatesAutoresizingMaskIntoConstraints = false
        addSubview(overlay)
        NSLayoutConstraint.activate([
            overlay.topAnchor.constraint(equalTo: topAnchor),
            overlay.bottomAnchor.constraint(equalTo: bottomAnchor),
            overlay.leadingAnchor.constraint(equalTo: leadingAnchor),
            overlay.trailingAnchor.constraint(equalTo: trailingAnchor)
        ])

        let pan = UIPanGestureRecognizer(target: self, action: #selector(onPan(_:)))
        pan.minimumNumberOfTouches = 1
        pan.maximumNumberOfTouches = 2
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(onPinch(_:)))
        let rotation = UIRotationGestureRecognizer(target: self, action: #selector(onRotate(_:)))
        let tap = UITapGestureRecognizer(target: self, action: #selector(onTap(_:)))
        let hold = UILongPressGestureRecognizer(target: self, action: #selector(onHold(_:)))
        hold.minimumPressDuration = 0.55
        hold.allowableMovement = 12
        let all: [UIGestureRecognizer] = [pan, pinch, rotation, tap, hold]
        for g in all {
            g.delegate = self
            addGestureRecognizer(g)
        }
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    // MARK: - Состояние

    func selectUnit(_ name: String?) {
        selectedUnit = name
        overlay.selectedUnit = name
        overlay.setNeedsDisplay()
        delegate?.canvasSelectionChanged(name)
    }

    /// Перестроить кадр редактора из ядра (после правки).
    func reload() {
        guard let ed = editor, !isPlaying else { return }
        guard let f = ed.renderBin(mode: 0, index: 0) else { return }
        apply(f)
        if let sel = selectedUnit, !f.handles.contains(where: { ed.unitName($0.unit) == sel }) {
            selectedUnit = nil
            overlay.selectedUnit = nil
            delegate?.canvasSelectionChanged(nil)
        }
        refreshOverlay()
        if !fitted { fitScene() }
    }

    /// Перерисовать последний кадр (пришли новые картинки или изменился масштаб экрана).
    private func reapply() {
        if let f = lastFrame { apply(f) }
    }

    private var lastBoundsSize = CGSize.zero
    /// Сколько пальцев сейчас на холсте. Считаем по касаниям самой вью, а не по
    /// распознавателям: палец, который просто лежит (без движения), не запускает
    /// `UIPanGestureRecognizer`, но камеру под ним двигать всё равно нельзя.
    private var fingersDown = 0
    /// Сдвиг центрирования, отложенный до того, как все пальцы отпустят холст.
    private var pendingRecenter = CGPoint.zero
    /// Есть ли сейчас жест, который сам управляет положением сцены.
    private var gestureActive: Bool { fingersDown > 0 }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        super.touchesBegan(touches, with: event)
        fingersDown += touches.count
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        super.touchesEnded(touches, with: event)
        fingersDown = max(0, fingersDown - touches.count)
        flushPendingRecenter()
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        super.touchesCancelled(touches, with: event)
        fingersDown = max(0, fingersDown - touches.count)
        flushPendingRecenter()
    }

    /// Пересчитывает положение содержимого под новый размер холста.
    ///
    /// Пока палец на холсте, размер менять «на лету» нельзя: содержимое уезжает
    /// из-под пальца — это и было «камера прыгает при смене кадров». Поэтому
    /// сдвиг копится и применяется один раз, когда все пальцы отпущены.
    override func layoutSubviews() {
        super.layoutSubviews()
        let size = bounds.size
        guard size != lastBoundsSize else { return }
        defer { lastBoundsSize = size }
        if !fitted, lastFrame != nil {
            // Первое вписывание сцены — жест ещё не начат, это не «прыжок».
            if !gestureActive { fitScene() }
            return
        }
        guard lastBoundsSize != .zero, size.width > 1, size.height > 1 else { return }
        let dx = (size.width - lastBoundsSize.width) / 2
        let dy = (size.height - lastBoundsSize.height) / 2
        guard abs(dx) > 0.5 || abs(dy) > 0.5 else { return }
        if gestureActive {
            pendingRecenter.x += dx
            pendingRecenter.y += dy
        } else {
            viewMatrix = viewMatrix.concatenating(CGAffineTransform(translationX: dx, y: dy))
            applyViewTransform()
            refreshOverlay()
        }
    }

    /// Применяет отложенное центрирование, когда пальцев на холсте не осталось.
    private func flushPendingRecenter() {
        guard fingersDown == 0 else { return }
        let d = pendingRecenter
        pendingRecenter = .zero
        guard abs(d.x) > 0.5 || abs(d.y) > 0.5 else { return }
        viewMatrix = viewMatrix.concatenating(CGAffineTransform(translationX: d.x, y: d.y))
        applyViewTransform()
        refreshOverlay()
    }

    /// Вписывает в экран **всё содержимое кадра**, а не только прямоугольник сцены.
    ///
    /// В правке позы точки персонажа часто уходят за кадр (в оригинале это нормально), и раньше
    /// они оказывались за краем холста — «часть объектов не видно». Теперь рамка вписывания
    /// считается по объединению кадра и всех точек скелетов.
    func fitScene() {
        guard bounds.width > 10, bounds.height > 10, let f = lastFrame else { return }
        // В камере и на воспроизведении показываем ровно кадр, в правке позы — весь скелет.
        let margin: CGFloat = isPreviewing ? 2 : 16
        let content = isPreviewing ? CGRect(x: 0, y: 0, width: f.width, height: f.height) : contentBounds(f)
        let w = max(content.width, 1)
        let h = max(content.height, 1)
        let s = min((bounds.width - margin * 2) / w, (bounds.height - margin * 2) / h)
        let tx = (bounds.width - w * s) / 2 - content.minX * s
        let ty = (bounds.height - h * s) / 2 - content.minY * s
        viewMatrix = CGAffineTransform(scaleX: s, y: s).concatenating(CGAffineTransform(translationX: tx, y: ty))
        fitted = true
        applyViewTransform()
        reapply()
    }

    /// Конец жеста распознавателя: если пальцев на холсте не осталось —
    /// применяем отложенное центрирование (одним движением, не под пальцем).
    private func endGesture() {
        flushPendingRecenter()
    }

    /// Начало жеста распознавателя. Отдельного состояния не нужно: пока на
    /// холсте есть палец, содержимое не пересчитывается (см. `fingersDown`).
    private func beginGesture() {
        // Если палец лёг и тут же начал жест — отложенный сдвиг уже некуда
        // применять до конца жеста, поэтому просто ждём `endGesture`.
    }

    /// Прямоугольник всего, что нужно видеть в правке позы: кадр сцены плюс все точки скелетов
    /// (с запасом под радиус маркера), чтобы ни одна точка не осталась за краем.
    private func contentBounds(_ f: BinFrame) -> CGRect {
        var r = CGRect(x: 0, y: 0, width: f.width, height: f.height)
        for h in f.handles {
            r = r.union(CGRect(x: CGFloat(h.x) - 14, y: CGFloat(h.y) - 14, width: 28, height: 28))
        }
        return r
    }

    /// Показываем то, что видит камера: воспроизведение или режим правки камеры.
    private var isPreviewing: Bool { isPlaying || mode == .camera }

    private var viewScale: CGFloat {
        let s = sqrt(viewMatrix.a * viewMatrix.a + viewMatrix.b * viewMatrix.b)
        return s > 0.0001 ? s : 1
    }

    private func toScene(_ p: CGPoint) -> CGPoint {
        p.applying(viewMatrix.inverted())
    }

    private func applyViewTransform() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        worldLayer.setAffineTransform(viewMatrix)
        CATransaction.commit()
        overlay.viewMatrix = viewMatrix
        overlay.setNeedsDisplay()
    }

    private func refreshOverlay() {
        overlay.frameData = lastFrame
        overlay.showHandles = !isPlaying && mode == .pose
        overlay.showCameraRect = !isPlaying && mode == .pose
        overlay.selectedUnit = selectedUnit
        overlay.viewMatrix = viewMatrix
        overlay.setNeedsDisplay()
    }

    // MARK: - Слои

    private static func cgColor(_ argb: UInt32) -> CGColor {
        UIColor(red: CGFloat((argb >> 16) & 0xFF) / 255, green: CGFloat((argb >> 8) & 0xFF) / 255,
                blue: CGFloat(argb & 0xFF) / 255, alpha: CGFloat((argb >> 24) & 0xFF) / 255).cgColor
    }

    private func groupLayer(at i: Int) -> GroupLayer {
        while groupLayers.count <= i {
            let g = GroupLayer()
            contentLayer.addSublayer(g.layer)
            groupLayers.append(g)
        }
        return groupLayers[i]
    }

    private func itemLayer(_ g: GroupLayer, _ i: Int) -> ItemLayer {
        while g.items.count <= i {
            let l = ItemLayer()
            g.layer.addSublayer(l.layer)
            g.items.append(l)
        }
        return g.items[i]
    }

    /// Раскладывает кадр по слоям: меняются только матрицы и картинки, без перерисовки.
    ///
    /// Камера теперь применяется ко всему кадру сразу (фон + юниты), а не только к юнитам:
    /// раньше фон стоял на месте, и при движении камеры казалось, что «камера работает только
    /// в зоне начального кадра». Край кадра режется по прямоугольнику сцены.
    private func apply(_ f: BinFrame) {
        lastFrame = f
        guard let store = store else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)

        let size = CGSize(width: f.width, height: f.height)
        let through = isPreviewing
        // Пункт 13: в редакторе не обрезаем сцену по кадру камеры, в предпросмотре — обрезаем.
        if cameraClip.masksToBounds != through { cameraClip.masksToBounds = through }
        cameraClip.bounds = CGRect(origin: .zero, size: size)
        cameraContent.bounds = CGRect(origin: .zero, size: size)
        cameraContent.setAffineTransform(through ? f.camera : .identity)
        contentLayer.bounds = CGRect(origin: .zero, size: size)

        let screenScale = traitCollection.displayScale
        let camScale = through ? CGFloat(hypot(f.camera.a, f.camera.b)) : 1
        let baseScale = viewScale * camScale * screenScale

        // Фон: картинка (если у кадра фон-файл) или цвет. Картинка двигается своей матрицей,
        // цвет заливки не двигаем — иначе за краем фона видно серый холст.
        store.beginFrame()
        if f.bgImageId != .max, let e = store.get(f.bgImageId, scale: baseScale) {
            bgLayer.setAffineTransform(f.bgMatrix)
            if bgImageId != f.bgImageId || bgMaxPixel != e.maxPixel {
                bgLayer.contents = e.image
                bgLayer.bounds = CGRect(origin: .zero, size: e.natural)
                bgImageId = f.bgImageId
                bgMaxPixel = e.maxPixel
            }
            bgLayer.backgroundColor = nil
        } else {
            bgLayer.contents = nil
            bgLayer.setAffineTransform(.identity)
            bgLayer.bounds = CGRect(origin: .zero, size: size)
            bgLayer.backgroundColor = SceneCanvasView.cgColor(f.bgARGB)
            bgImageId = .max
            bgMaxPixel = -1
        }

        for (gi, g) in f.groups.enumerated() {
            let gl = groupLayer(at: gi)
            gl.layer.bounds = CGRect(origin: .zero, size: size)
            gl.layer.isHidden = false
            gl.layer.opacity = Float(max(0, min(1, g.alpha)))
            for (ii, it) in g.items.enumerated() {
                let il = itemLayer(gl, ii)
                let scale = CGFloat(hypot(it.m.a, it.m.b)) * baseScale
                guard let e = store.get(it.image, scale: scale) else {
                    il.layer.isHidden = true
                    continue
                }
                if il.imageId != it.image || il.lod != e.maxPixel {
                    il.layer.contents = e.image
                    il.layer.bounds = CGRect(origin: .zero, size: e.natural)
                    il.imageId = it.image
                    il.lod = e.maxPixel
                }
                il.layer.isHidden = false
                il.layer.setAffineTransform(it.m)
            }
            if gl.items.count > g.items.count {
                for k in g.items.count..<gl.items.count { gl.items[k].layer.isHidden = true }
            }
        }
        if groupLayers.count > f.groups.count {
            for k in f.groups.count..<groupLayers.count { groupLayers[k].layer.isHidden = true }
        }
        store.endFrame()
        CATransaction.commit()
    }

    // MARK: - Касания

    private func name(of unit: UInt32) -> String? { editor?.unitName(unit) }

    private func hitHandle(at p: CGPoint) -> (unit: String, id: Int, pos: CGPoint)? {
        guard let f = lastFrame else { return nil }
        var best: (unit: String, id: Int, pos: CGPoint)?
        var bestD: CGFloat = 28
        for h in f.handles {
            let sp = CGPoint(x: h.x, y: h.y).applying(viewMatrix)
            var d = hypot(sp.x - p.x, sp.y - p.y)
            guard let n = name(of: h.unit) else { continue }
            if n == selectedUnit { d -= 6 }
            if d < bestD {
                bestD = d
                best = (n, Int(h.id), CGPoint(x: h.x, y: h.y))
            }
        }
        return best
    }

    /// Ближайшая к точке касания кость (отрезок между точкой и её родителем), у любого юнита.
    private func hitBone(at p: CGPoint) -> String? {
        guard let f = lastFrame else { return nil }
        var pos: [UInt64: CGPoint] = [:]
        func key(_ unit: UInt32, _ id: Int32) -> UInt64 { (UInt64(unit) << 32) | UInt64(UInt32(bitPattern: id)) }
        for h in f.handles { pos[key(h.unit, h.id)] = CGPoint(x: h.x, y: h.y).applying(viewMatrix) }
        var bestUnit: UInt32?
        var bestD: CGFloat = 30
        for h in f.handles {
            guard let b = pos[key(h.unit, h.id)] else { continue }
            var d = hypot(b.x - p.x, b.y - p.y)
            if h.parent >= 0, let a = pos[key(h.unit, h.parent)] {
                let abx = b.x - a.x, aby = b.y - a.y
                let len2 = abx * abx + aby * aby
                var t: CGFloat = 0
                if len2 > 0.0001 { t = max(0, min(1, ((p.x - a.x) * abx + (p.y - a.y) * aby) / len2)) }
                d = min(d, hypot(a.x + abx * t - p.x, a.y + aby * t - p.y))
            }
            if d < bestD {
                bestD = d
                bestUnit = h.unit
            }
        }
        return bestUnit.flatMap { name(of: $0) }
    }

    /// Кость под пальцем: возвращает дочернюю точку (её и тянем — кость повернётся вокруг родителя).
    private func hitBoneHandle(at p: CGPoint) -> (unit: String, id: Int, pos: CGPoint)? {
        guard let f = lastFrame else { return nil }
        var pos: [UInt64: CGPoint] = [:]
        func key(_ unit: UInt32, _ id: Int32) -> UInt64 { (UInt64(unit) << 32) | UInt64(UInt32(bitPattern: id)) }
        for h in f.handles { pos[key(h.unit, h.id)] = CGPoint(x: h.x, y: h.y).applying(viewMatrix) }
        var best: (unit: String, id: Int, pos: CGPoint)?
        var bestD: CGFloat = 26
        for h in f.handles where h.parent >= 0 {
            guard let b = pos[key(h.unit, h.id)], let a = pos[key(h.unit, h.parent)] else { continue }
            let abx = b.x - a.x, aby = b.y - a.y
            let len2 = abx * abx + aby * aby
            var t: CGFloat = 0
            if len2 > 0.0001 { t = max(0, min(1, ((p.x - a.x) * abx + (p.y - a.y) * aby) / len2)) }
            let d = hypot(a.x + abx * t - p.x, a.y + aby * t - p.y)
            guard let n = name(of: h.unit) else { continue }
            if d < bestD {
                bestD = d
                best = (n, Int(h.id), CGPoint(x: h.x, y: h.y))
            }
        }
        return best
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                           shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        true
    }

    @objc private func onTap(_ g: UITapGestureRecognizer) {
        if isPlaying {
            stopPlayback()
            return
        }
        guard mode == .pose else { return }
        if let h = hitHandle(at: g.location(in: self)) {
            selectUnit(h.unit)
        } else if let u = hitBone(at: g.location(in: self)) {
            selectUnit(u)
        } else {
            selectUnit(nil)
        }
    }

    @objc private func onHold(_ g: UILongPressGestureRecognizer) {
        guard g.state == .began, !isPlaying, mode == .pose else { return }
        if let u = hitBone(at: g.location(in: self)) {
            selectUnit(u)
            delegate?.canvasLongPress(unit: u)
        }
    }

    @objc private func onPan(_ g: UIPanGestureRecognizer) {
        if isPlaying { return }
        switch g.state {
        case .began:
            beginGesture()
            // Отсчёт ведём от того положения, в котором жест распознан: до `.began`
            // палец уже мог сдвинуться на порог распознавания, и если взять ноль,
            // первый шаг дёргал сцену на этот порог (особенно заметно при смене кадров).
            lastPan = g.translation(in: self)
            drag = nil
            cameraEditing = false
            let p = g.location(in: self)
            // Палец к моменту .began уже сдвинулся: ищем точку там, где касание началось,
            // иначе быстрое движение «мимо» точки уводило жест в перемещение холста.
            let t0 = g.translation(in: self)
            let start = CGPoint(x: p.x - t0.x, y: p.y - t0.y)
            // Сначала точка, потом кость: палец, попавший по кости, вращает её (тянем дочернюю точку).
            let target = hitHandle(at: start) ?? hitHandle(at: p)
                ?? hitBoneHandle(at: start) ?? hitBoneHandle(at: p)
            if mode == .pose, g.numberOfTouches == 1, let h = target {
                selectUnit(h.unit)
                editor?.exec(["op": "begin_edit"])
                let sc = toScene(p)
                drag = (h.unit, h.id, CGPoint(x: h.pos.x - sc.x, y: h.pos.y - sc.y))
            } else if mode == .camera {
                editor?.exec(["op": "begin_edit"])
                cameraEditing = true
            }
        case .changed:
            let t = g.translation(in: self)
            let d = CGPoint(x: t.x - lastPan.x, y: t.y - lastPan.y)
            lastPan = t
            if let dr = drag {
                let s = toScene(g.location(in: self))
                let x = Double(s.x + dr.offset.x)
                let y = Double(s.y + dr.offset.y)
                if x.isFinite && y.isFinite {
                    editor?.exec(["op": "drag_point", "unit": dr.unit, "id": dr.id, "x": x, "y": y])
                    reload()
                }
            } else if mode == .camera {
                let k = viewScale
                cameraTransform(dx: Double(d.x / k), dy: Double(d.y / k), k: 1, rot: 0, pivot: .zero)
            } else {
                viewMatrix = viewMatrix.concatenating(CGAffineTransform(translationX: d.x, y: d.y))
                applyViewTransform()
            }
        case .ended, .cancelled, .failed:
            if drag != nil || cameraEditing {
                delegate?.canvasDidEdit()
            }
            drag = nil
            cameraEditing = false
            reapply()
            endGesture()
        default:
            break
        }
    }

    @objc private func onPinch(_ g: UIPinchGestureRecognizer) {
        if isPlaying { return }
        switch g.state {
        case .began:
            beginGesture()
            lastScale = g.scale
            if mode == .camera {
                editor?.exec(["op": "begin_edit"])
                cameraEditing = true
            }
        case .changed:
            let k = g.scale / lastScale
            lastScale = g.scale
            guard k.isFinite, k > 0 else { return }
            let c = g.location(in: self)
            if mode == .camera {
                cameraTransform(dx: 0, dy: 0, k: Double(k), rot: 0, pivot: toScene(c))
            } else {
                let t = CGAffineTransform(translationX: -c.x, y: -c.y)
                    .concatenating(CGAffineTransform(scaleX: k, y: k))
                    .concatenating(CGAffineTransform(translationX: c.x, y: c.y))
                viewMatrix = viewMatrix.concatenating(t)
                applyViewTransform()
            }
        case .ended, .cancelled, .failed:
            if cameraEditing { delegate?.canvasDidEdit() }
            cameraEditing = false
            reapply()
            endGesture()
        default:
            break
        }
    }

    @objc private func onRotate(_ g: UIRotationGestureRecognizer) {
        if isPlaying || mode != .camera { return }
        switch g.state {
        case .began:
            beginGesture()
            lastRotation = g.rotation
            editor?.exec(["op": "begin_edit"])
            cameraEditing = true
        case .changed:
            let d = g.rotation - lastRotation
            lastRotation = g.rotation
            cameraTransform(dx: 0, dy: 0, k: 1, rot: Double(d) * 180 / Double.pi, pivot: toScene(g.location(in: self)))
        case .ended, .cancelled, .failed:
            if cameraEditing { delegate?.canvasDidEdit() }
            cameraEditing = false
            endGesture()
        default:
            break
        }
    }

    private func cameraTransform(dx: Double, dy: Double, k: Double, rot: Double, pivot: CGPoint) {
        let px = Double(pivot.x), py = Double(pivot.y)
        guard dx.isFinite, dy.isFinite, k.isFinite, rot.isFinite, px.isFinite, py.isFinite else { return }
        editor?.exec(["op": "transform_camera", "dx": dx, "dy": dy, "k": k, "rot": rot, "px": px, "py": py])
        reload()
    }

    // MARK: - Воспроизведение

    func startPlayback() {
        guard let ed = editor, !isPlaying else { return }
        let len = ed.playbackLength
        guard len > 1 else { return }
        interframes = ed.state?.interframes ?? 24
        playLength = len
        lastIndex = -1
        isPlaying = true
        fitted = false
        fitScene()
        refreshOverlay()
        playStart = CACurrentMediaTime()
        let l = CADisplayLink(target: self, selector: #selector(tick(_:)))
        l.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)
        l.add(to: .main, forMode: .common)
        link = l
    }

    func stopPlayback() {
        guard isPlaying else { return }
        link?.invalidate()
        link = nil
        isPlaying = false
        fitted = false
        reload()
        fitScene()
        delegate?.canvasPlaybackStopped()
    }

    @objc private func tick(_ l: CADisplayLink) {
        let idx = Int((CACurrentMediaTime() - playStart) * fps)
        if idx >= playLength {
            stopPlayback()
            return
        }
        if idx == lastIndex { return }
        lastIndex = idx
        if let f = editor?.renderBin(mode: 1, index: Int32(idx)) {
            apply(f)
        }
        delegate?.canvasPlaybackFrame(key: idx / (interframes + 1))
    }
}
