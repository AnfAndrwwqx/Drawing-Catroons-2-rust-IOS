import UIKit

/// Иконки оригинала (из ресурсов приложения), лежат в Editor/Icons.
func icon(_ name: String) -> UIImage? {
    UIImage(named: name)
}

enum Palette {
    static let rail = UIColor(red: 0.13, green: 0.13, blue: 0.18, alpha: 1)
    static let panel = UIColor(red: 0.12, green: 0.12, blue: 0.13, alpha: 1)
    static let strip = UIColor(red: 0.2, green: 0.21, blue: 0.27, alpha: 1)
    static let green = UIColor(red: 0.48, green: 0.77, blue: 0.07, alpha: 1)
    static let teal = UIColor(red: 0.0, green: 0.76, blue: 0.48, alpha: 1)
    static let blue = UIColor(red: 0.24, green: 0.6, blue: 0.85, alpha: 1)
    static let undo = UIColor(red: 0.18, green: 0.62, blue: 0.88, alpha: 1)
    static let grayText = UIColor(white: 0.6, alpha: 1)
    static let cyan = UIColor(red: 0.16, green: 0.77, blue: 0.9, alpha: 1)

    // Пункт 12 списка: шрифты интерфейса на ~20 % крупнее и заметно жирнее,
    // заголовки — отдельным уровнем. Значения держим здесь, чтобы правки были
    // в одном месте и не расползались по экранам.

    /// Подпись кнопки на панели (было 10 — стало 12, вес полужирный).
    static let buttonFontSize: CGFloat = 12
    /// Заголовок группы/пака в списке.
    static var headerFont: UIFont { .systemFont(ofSize: 17, weight: .semibold) }
    /// Обычная строка списка.
    static var bodyFont: UIFont { .systemFont(ofSize: 16, weight: .medium) }
    /// Подпись мелким шрифтом (автор, единицы измерения).
    static var captionFont: UIFont { .systemFont(ofSize: 13, weight: .regular) }
    /// Заголовок панели свойств.
    static var titleFont: UIFont { .systemFont(ofSize: 16, weight: .bold) }
    /// Цифры кадров на ленте.
    static var frameNumberFont: UIFont { .monospacedDigitSystemFont(ofSize: 12, weight: .semibold) }
}

/// Кнопка «иконка + подпись» как на боковых панелях оригинала.
final class IconButton: UIControl {
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let normalImage: UIImage?
    private let selectedImage: UIImage?
    private let normalTitleColor: UIColor
    /// Цвет подложки, когда кнопка выбрана.
    var activeColor = UIColor(white: 0.35, alpha: 1)

    init(title: String, icon iconName: String, selectedIcon: String? = nil, iconSize: CGFloat = 34,
         titleColor: UIColor = .white, fontSize: CGFloat = Palette.buttonFontSize) {
        normalImage = icon(iconName)
        selectedImage = selectedIcon.flatMap { icon($0) }
        normalTitleColor = titleColor
        super.init(frame: .zero)
        isExclusiveTouch = false

        iconView.image = normalImage
        iconView.contentMode = .scaleAspectFit
        iconView.translatesAutoresizingMaskIntoConstraints = false
        iconView.isUserInteractionEnabled = false

        titleLabel.text = title
        titleLabel.textColor = titleColor
        titleLabel.font = UIFont.systemFont(ofSize: fontSize, weight: .semibold)
        titleLabel.textAlignment = .center
        titleLabel.numberOfLines = 2
        titleLabel.adjustsFontSizeToFitWidth = true
        titleLabel.minimumScaleFactor = 0.7
        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.isUserInteractionEnabled = false

        addSubview(iconView)
        addSubview(titleLabel)
        NSLayoutConstraint.activate([
            iconView.centerXAnchor.constraint(equalTo: centerXAnchor),
            iconView.topAnchor.constraint(equalTo: topAnchor, constant: 6),
            iconView.widthAnchor.constraint(equalToConstant: iconSize),
            iconView.heightAnchor.constraint(equalToConstant: iconSize),
            titleLabel.topAnchor.constraint(equalTo: iconView.bottomAnchor, constant: 2),
            titleLabel.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 2),
            titleLabel.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -2),
            titleLabel.bottomAnchor.constraint(lessThanOrEqualTo: bottomAnchor, constant: -2)
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    func setTitle(_ t: String) {
        titleLabel.text = t
    }

    override var isSelected: Bool {
        didSet { refresh() }
    }

    override var isHighlighted: Bool {
        didSet { refresh() }
    }

    override var isEnabled: Bool {
        didSet { alpha = isEnabled ? 1 : 0.38 }
    }

    private func refresh() {
        iconView.image = (isSelected ? selectedImage : nil) ?? normalImage
        titleLabel.textColor = isSelected ? .white : normalTitleColor
        backgroundColor = isSelected ? activeColor : (isHighlighted ? UIColor(white: 1, alpha: 0.12) : .clear)
    }
}

/// Лента кадров справа: до 20 точек, текущий кадр подсвечен; можно проводить пальцем.
final class FrameStripView: UIView {
    var count = 1 {
        didSet { setNeedsDisplay() }
    }
    var current = 0 {
        didSet { setNeedsDisplay() }
    }
    var onSelect: ((Int) -> Void)?
    private let rows = 20
    private var lastSent = -1

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isMultipleTouchEnabled = true
        contentMode = .redraw
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    private var visibleRange: (first: Int, n: Int) {
        let n = min(rows, max(count, 1))
        let first = max(0, min(count - n, current - n / 2))
        return (first, n)
    }

    private var rowHeight: CGFloat {
        min(bounds.height / CGFloat(rows), 24)
    }

    override func draw(_ rect: CGRect) {
        let w = visibleRange
        let rh = rowHeight
        let dot = icon("frame_stick_notsel")
        let sel = icon("frame_stick_sel")
        let attrs: [NSAttributedString.Key: Any] = [
            .font: Palette.frameNumberFont,
            .foregroundColor: UIColor.white
        ]
        let small: [NSAttributedString.Key: Any] = [
            .font: UIFont.monospacedDigitSystemFont(ofSize: 10, weight: .medium),
            .foregroundColor: UIColor(white: 1, alpha: 0.55)
        ]
        for r in 0..<w.n {
            let idx = w.first + r
            let cy = CGFloat(r) * rh + rh / 2
            let isCur = idx == current
            let d: CGFloat = isCur ? 14 : 8
            let cx = bounds.width * 0.62
            let img = isCur ? sel : dot
            img?.draw(in: CGRect(x: cx - d / 2, y: cy - d / 2, width: d, height: d))
            if isCur || idx == 0 || idx == count - 1 || (idx + 1) % 5 == 0 {
                let t = "\(idx + 1)" as NSString
                let a = isCur ? attrs : small
                let size = t.size(withAttributes: a)
                t.draw(at: CGPoint(x: cx - d / 2 - 3 - size.width, y: cy - size.height / 2), withAttributes: a)
            }
        }
    }

    private func frameIndex(at p: CGPoint) -> Int {
        let w = visibleRange
        let r = max(0, min(w.n - 1, Int(p.y / rowHeight)))
        return w.first + r
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        lastSent = -1
        send(touches)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        send(touches)
    }

    private func send(_ touches: Set<UITouch>) {
        guard let t = touches.first else { return }
        let i = frameIndex(at: t.location(in: self))
        if i != lastSent && i != current {
            lastSent = i
            onSelect?(i)
        }
    }
}
