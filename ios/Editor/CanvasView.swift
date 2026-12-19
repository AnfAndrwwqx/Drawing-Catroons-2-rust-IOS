import UIKit

enum EditMode {
    /// Правка поз: видна вся сцена, точки скелета, рамка камеры.
    case pose
    /// Правка камеры: видно то, что видит камера; жесты двигают, масштабируют и вращают картинку.
    case camera
}

protocol CanvasDelegate: AnyObject {
    /// Сцена изменилась (перетащили точку, подвинули камеру).
    func canvasDidEdit()
    func canvasSelectionChanged(_ unit: String?)
    func canvasPlaybackFrame(key: Int)
    func canvasPlaybackStopped()
}

/// Холст редактора. Все жесты (одним и двумя пальцами, щипок, поворот) работают одновременно
/// друг с другом и не мешают кнопкам панели: кнопки — отдельные вью.
final class CanvasView: UIView, UIGestureRecognizerDelegate {
    weak var delegate: CanvasDelegate?
    var editor: Editor? {
        didSet {
            imageCache.removeAll()
            missingImages.removeAll()
            fitted = false
            reload()
        }
    }
    var mode: EditMode = .pose {
        didSet {
            reload()
        }
    }
    private(set) var selectedUnit: String?
    private(set) var isPlaying = false

    private var current: RenderFrame?
    private var viewMatrix = CGAffineTransform.identity
    private var fitted = false
    private var imageCache: [String: UIImage] = [:]
    private var missingImages = Set<String>()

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
        backgroundColor = UIColor(white: 0.12, alpha: 1)
        isMultipleTouchEnabled = true
        isOpaque = true
        contentMode = .redraw
        let pan = UIPanGestureRecognizer(target: self, action: #selector(onPan(_:)))
        pan.minimumNumberOfTouches = 1
        pan.maximumNumberOfTouches = 2
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(onPinch(_:)))
        let rotation = UIRotationGestureRecognizer(target: self, action: #selector(onRotate(_:)))
        let tap = UITapGestureRecognizer(target: self, action: #selector(onTap(_:)))
        let all: [UIGestureRecognizer] = [pan, pinch, rotation, tap]
        for g in all {
            g.delegate = self
            addGestureRecognizer(g)
        }
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    // MARK: - Состояние

    func reload() {
        if !isPlaying {
            current = editor?.render(mode: 0, index: 0)
            if let sel = selectedUnit, current?.handles.contains(where: { $0.unit == sel }) != true {
                selectedUnit = nil
                delegate?.canvasSelectionChanged(nil)
            }
        }
        if !fitted { fitScene() }
        setNeedsDisplay()
    }

    func selectUnit(_ name: String?) {
        selectedUnit = name
        delegate?.canvasSelectionChanged(name)
        setNeedsDisplay()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if !fitted { fitScene() }
    }

    /// Вписывает сцену в экран.
    func fitScene() {
        guard bounds.width > 10, bounds.height > 10 else { return }
        let w = CGFloat(current?.w ?? editor?.state?.width ?? 480)
        let h = CGFloat(current?.h ?? editor?.state?.height ?? 320)
        let margin: CGFloat = 16
        let s = min((bounds.width - margin * 2) / w, (bounds.height - margin * 2) / h)
        let tx = (bounds.width - w * s) / 2
        let ty = (bounds.height - h * s) / 2
        viewMatrix = CGAffineTransform(scaleX: s, y: s).concatenating(CGAffineTransform(translationX: tx, y: ty))
        fitted = true
        setNeedsDisplay()
    }

    private var viewScale: CGFloat {
        let s = sqrt(viewMatrix.a * viewMatrix.a + viewMatrix.b * viewMatrix.b)
        return s > 0.0001 ? s : 1
    }

    private func toScene(_ p: CGPoint) -> CGPoint {
        p.applying(viewMatrix.inverted())
    }

    // MARK: - Рисование

    private func affine(_ m: [Double]) -> CGAffineTransform {
        guard m.count == 6 else { return .identity }
        return CGAffineTransform(a: CGFloat(m[0]), b: CGFloat(m[1]), c: CGFloat(m[2]),
                                 d: CGFloat(m[3]), tx: CGFloat(m[4]), ty: CGFloat(m[5]))
    }

    private func color(_ hex: String?) -> UIColor {
        guard var s = hex?.trimmingCharacters(in: .whitespaces), s.hasPrefix("#") else {
            return UIColor(white: 0.85, alpha: 1)
        }
        s.removeFirst()
        guard let v = UInt32(s, radix: 16) else { return UIColor(white: 0.85, alpha: 1) }
        if s.count == 8 {
            return UIColor(red: CGFloat((v >> 16) & 0xFF) / 255, green: CGFloat((v >> 8) & 0xFF) / 255,
                           blue: CGFloat(v & 0xFF) / 255, alpha: CGFloat((v >> 24) & 0xFF) / 255)
        }
        return UIColor(red: CGFloat((v >> 16) & 0xFF) / 255, green: CGFloat((v >> 8) & 0xFF) / 255,
                       blue: CGFloat(v & 0xFF) / 255, alpha: 1)
    }

    private func image(_ id: String) -> UIImage? {
        if let i = imageCache[id] { return i }
        if missingImages.contains(id) { return nil }
        guard let data = editor?.imageData(id), let img = UIImage(data: data) else {
            missingImages.insert(id)
            return nil
        }
        imageCache[id] = img
        return img
    }

    override func draw(_ rect: CGRect) {
        guard let ctx = UIGraphicsGetCurrentContext(), let f = current else { return }
        let sceneRect = CGRect(x: 0, y: 0, width: f.w, height: f.h)
        let cam = affine(f.camera)
        let throughCamera = isPlaying || mode == .camera

        ctx.saveGState()
        ctx.concatenate(viewMatrix)
        ctx.interpolationQuality = .high

        // фон сцены
        ctx.setFillColor(color(f.bg_color).cgColor)
        ctx.fill(sceneRect)

        ctx.saveGState()
        if throughCamera {
            ctx.clip(to: sceneRect)
            ctx.concatenate(cam)
        }
        for g in f.groups {
            let layered = g.alpha < 0.999
            if layered {
                ctx.setAlpha(CGFloat(max(0, g.alpha)))
                ctx.beginTransparencyLayer(auxiliaryInfo: nil)
            }
            for it in g.items {
                guard let img = image(it.image) else { continue }
                ctx.saveGState()
                ctx.concatenate(affine(it.m))
                img.draw(in: CGRect(origin: .zero, size: img.size))
                ctx.restoreGState()
            }
            if layered {
                ctx.endTransparencyLayer()
                ctx.setAlpha(1)
            }
        }
        ctx.restoreGState()

        // рамка сцены
        ctx.setStrokeColor(UIColor(white: 1, alpha: 0.5).cgColor)
        ctx.setLineWidth(1 / viewScale)
        ctx.stroke(sceneRect)

        if !isPlaying && mode == .pose {
            // рамка камеры: что окажется в кадре
            let inv = cam.inverted()
            let corners = [CGPoint(x: 0, y: 0), CGPoint(x: f.w, y: 0), CGPoint(x: f.w, y: f.h), CGPoint(x: 0, y: f.h)]
                .map { $0.applying(inv) }
            ctx.setStrokeColor(UIColor.systemOrange.cgColor)
            ctx.setLineWidth(2 / viewScale)
            ctx.setLineDash(phase: 0, lengths: [8 / viewScale, 5 / viewScale])
            ctx.beginPath()
            ctx.move(to: corners[0])
            for c in corners.dropFirst() { ctx.addLine(to: c) }
            ctx.closePath()
            ctx.strokePath()
            ctx.setLineDash(phase: 0, lengths: [])
            drawHandles(ctx, f)
        }
        ctx.restoreGState()
    }

    private func drawHandles(_ ctx: CGContext, _ f: RenderFrame) {
        let r = 7 / viewScale
        var byUnit: [String: [RenderHandle]] = [:]
        for h in f.handles { byUnit[h.unit, default: []].append(h) }
        for (unit, hs) in byUnit {
            let selected = unit == selectedUnit
            let alpha: CGFloat = (selectedUnit == nil || selected) ? 1 : 0.3
            var pos: [Int: CGPoint] = [:]
            for h in hs { pos[h.id] = CGPoint(x: h.x, y: h.y) }
            ctx.setLineWidth((selected ? 2.5 : 1.5) / viewScale)
            ctx.setStrokeColor(UIColor.systemTeal.withAlphaComponent(alpha).cgColor)
            for h in hs {
                if let par = h.parent, let a = pos[par], let b = pos[h.id] {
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

    // MARK: - Касания

    private func hitHandle(at p: CGPoint) -> RenderHandle? {
        guard let f = current else { return nil }
        var best: RenderHandle?
        var bestD: CGFloat = 28
        for h in f.handles {
            let sp = CGPoint(x: h.x, y: h.y).applying(viewMatrix)
            var d = hypot(sp.x - p.x, sp.y - p.y)
            if h.unit == selectedUnit { d -= 6 }
            if d < bestD {
                bestD = d
                best = h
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
        } else {
            selectUnit(nil)
        }
    }

    @objc private func onPan(_ g: UIPanGestureRecognizer) {
        if isPlaying { return }
        switch g.state {
        case .began:
            lastPan = .zero
            drag = nil
            cameraEditing = false
            let p = g.location(in: self)
            if mode == .pose, g.numberOfTouches == 1, let h = hitHandle(at: p) {
                selectUnit(h.unit)
                editor?.exec(["op": "begin_edit"])
                let s = toScene(p)
                drag = (h.unit, h.id, CGPoint(x: CGFloat(h.x) - s.x, y: CGFloat(h.y) - s.y))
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
                setNeedsDisplay()
            }
        case .ended, .cancelled, .failed:
            if drag != nil || cameraEditing {
                delegate?.canvasDidEdit()
            }
            drag = nil
            cameraEditing = false
        default:
            break
        }
    }

    @objc private func onPinch(_ g: UIPinchGestureRecognizer) {
        if isPlaying { return }
        switch g.state {
        case .began:
            lastScale = 1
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
                setNeedsDisplay()
            }
        case .ended, .cancelled, .failed:
            if cameraEditing { delegate?.canvasDidEdit() }
            cameraEditing = false
        default:
            break
        }
    }

    @objc private func onRotate(_ g: UIRotationGestureRecognizer) {
        if isPlaying || mode != .camera { return }
        switch g.state {
        case .began:
            lastRotation = 0
            editor?.exec(["op": "begin_edit"])
            cameraEditing = true
        case .changed:
            let d = g.rotation - lastRotation
            lastRotation = g.rotation
            cameraTransform(dx: 0, dy: 0, k: 1, rot: Double(d) * 180 / Double.pi, pivot: toScene(g.location(in: self)))
        case .ended, .cancelled, .failed:
            if cameraEditing { delegate?.canvasDidEdit() }
            cameraEditing = false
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
        playStart = CACurrentMediaTime()
        let l = CADisplayLink(target: self, selector: #selector(tick(_:)))
        l.preferredFramesPerSecond = Int(fps)
        l.add(to: .main, forMode: .common)
        link = l
        setNeedsDisplay()
    }

    func stopPlayback() {
        guard isPlaying else { return }
        link?.invalidate()
        link = nil
        isPlaying = false
        reload()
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
        if let f = editor?.render(mode: 1, index: Int32(idx)) {
            current = f
            setNeedsDisplay()
        }
        delegate?.canvasPlaybackFrame(key: idx / (interframes + 1))
    }
}
