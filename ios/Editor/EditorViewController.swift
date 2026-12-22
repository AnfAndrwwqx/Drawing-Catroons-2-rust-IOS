import UIKit
import SwiftUI

/// Экран редактора в раскладке оригинала: слева панель (меню, ПУСК, ДОБАВИТЬ, РЕДАКТ., РЕД. КАДР, ОТМЕНА)
/// и выезжающая панель действий, по центру холст, справа лента кадров со стрелками.
/// Все панели и холст -- отдельные вью, поэтому одним пальцем можно жать кнопки, а другим двигать холст.
final class EditorViewController: UIViewController, SceneCanvasDelegate {
    private enum Tab { case none, props, frame }

    private let editor: Editor
    private let fileURL: URL
    var onClose: (() -> Void)?

    private let canvas = SceneCanvasView(frame: .zero)
    private let rail = UIView()
    private let panel = UIView()
    private let panelScroll = UIScrollView()
    private let panelStack = UIStackView()
    private var panelWidth: NSLayoutConstraint!
    private let strip = UIView()
    private let frameStrip = FrameStripView()
    private let infoLabel = UILabel()
    private let toastLabel = UILabel()
    private let cameraChip = UIButton(type: .system)
    private var drawer: UIView?

    private var playButton: IconButton!
    private var insertButton: IconButton!
    private var propsButton: IconButton!
    /// Подпись процента рядом с ползунком прозрачности.
    private weak var opacityCaption: UILabel?
    private var frameButton: IconButton!
    private var undoButton: IconButton!

    private var selectedTab: Tab = .none
    private var mode: EditMode = .pose

    init(editor: Editor, fileURL: URL) {
        self.editor = editor
        self.fileURL = fileURL
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    override var prefersStatusBarHidden: Bool { true }
    override var prefersHomeIndicatorAutoHidden: Bool { true }

    // MARK: - Сборка экрана

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = Palette.rail
        view.isMultipleTouchEnabled = true
        buildRail()
        buildPanel()
        buildStrip()
        buildCanvasOverlays()
        layoutAll()
        canvas.delegate = self
        canvas.editor = editor
        refreshUI()
        NotificationCenter.default.addObserver(self, selector: #selector(autosave),
                                               name: UIApplication.willResignActiveNotification, object: nil)
        devLog(1, "editor", "Экран редактора открыт: \(fileURL.lastPathComponent)")
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        OrientationLock.set(.landscape, scene: view.window?.windowScene)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        OrientationLock.set(.landscape, scene: view.window?.windowScene)
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        OrientationLock.set(.allButUpsideDown, scene: view.window?.windowScene)
    }

    private func buildRail() {
        rail.backgroundColor = Palette.rail
        rail.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(rail)

        let menu = UIButton(type: .custom)
        menu.setImage(icon("main_btn_nav"), for: .normal)
        menu.imageView?.contentMode = .scaleAspectFit
        menu.imageEdgeInsets = UIEdgeInsets(top: 8, left: 18, bottom: 8, right: 18)
        menu.addTarget(self, action: #selector(menuTapped), for: .touchUpInside)
        menu.translatesAutoresizingMaskIntoConstraints = false
        menu.heightAnchor.constraint(equalToConstant: 46).isActive = true

        playButton = IconButton(title: "ПУСК", icon: "main_btn_play", titleColor: Palette.grayText)
        insertButton = IconButton(title: "ДОБАВИТЬ", icon: "main_btn_insert", selectedIcon: "main_btn_insert_sel",
                                  titleColor: Palette.green)
        insertButton.activeColor = UIColor(red: 0.55, green: 0.76, blue: 0.29, alpha: 1)
        propsButton = IconButton(title: "РЕДАКТ.", icon: "main_btn_props", selectedIcon: "main_btn_props_sel",
                                 titleColor: Palette.teal)
        propsButton.activeColor = UIColor(red: 0.29, green: 0.66, blue: 0.54, alpha: 1)
        frameButton = IconButton(title: "РЕД. КАДР", icon: "main_btn_frames", selectedIcon: "main_btn_frames_sel",
                                 titleColor: Palette.blue)
        frameButton.activeColor = UIColor(red: 0.24, green: 0.6, blue: 0.82, alpha: 1)
        undoButton = IconButton(title: "ОТМЕНА", icon: "main_btn_undo_normal", titleColor: Palette.undo)

        playButton.addTarget(self, action: #selector(playTapped), for: .touchUpInside)
        insertButton.addTarget(self, action: #selector(insertTapped), for: .touchUpInside)
        propsButton.addTarget(self, action: #selector(propsTapped), for: .touchUpInside)
        frameButton.addTarget(self, action: #selector(frameTabTapped), for: .touchUpInside)
        undoButton.addTarget(self, action: #selector(undoTapped), for: .touchUpInside)

        let buttons = UIStackView(arrangedSubviews: [playButton, insertButton, propsButton, frameButton, undoButton])
        buttons.axis = .vertical
        buttons.distribution = .fillEqually
        let outer = UIStackView(arrangedSubviews: [menu, buttons])
        outer.axis = .vertical
        outer.distribution = .fill
        outer.translatesAutoresizingMaskIntoConstraints = false
        rail.addSubview(outer)
        let g = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            outer.topAnchor.constraint(equalTo: g.topAnchor),
            outer.bottomAnchor.constraint(equalTo: g.bottomAnchor),
            outer.leadingAnchor.constraint(equalTo: rail.leadingAnchor),
            outer.trailingAnchor.constraint(equalTo: rail.trailingAnchor)
        ])
    }

    private func buildPanel() {
        panel.backgroundColor = Palette.panel
        panel.clipsToBounds = true
        panel.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(panel)

        panelScroll.translatesAutoresizingMaskIntoConstraints = false
        panelScroll.showsVerticalScrollIndicator = false
        panelScroll.delaysContentTouches = false
        panel.addSubview(panelScroll)
        panelStack.axis = .vertical
        panelStack.spacing = 2
        panelStack.translatesAutoresizingMaskIntoConstraints = false
        panelScroll.addSubview(panelStack)
        let g = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            panelScroll.topAnchor.constraint(equalTo: g.topAnchor),
            panelScroll.bottomAnchor.constraint(equalTo: g.bottomAnchor),
            panelScroll.leadingAnchor.constraint(equalTo: panel.leadingAnchor),
            panelScroll.trailingAnchor.constraint(equalTo: panel.trailingAnchor),
            panelStack.topAnchor.constraint(equalTo: panelScroll.contentLayoutGuide.topAnchor),
            panelStack.bottomAnchor.constraint(equalTo: panelScroll.contentLayoutGuide.bottomAnchor),
            panelStack.leadingAnchor.constraint(equalTo: panelScroll.contentLayoutGuide.leadingAnchor),
            panelStack.trailingAnchor.constraint(equalTo: panelScroll.contentLayoutGuide.trailingAnchor),
            panelStack.widthAnchor.constraint(equalTo: panelScroll.frameLayoutGuide.widthAnchor)
        ])
    }

    private func buildStrip() {
        strip.backgroundColor = Palette.strip
        strip.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(strip)

        let up = UIButton(type: .custom)
        up.setImage(icon("main_prev_frame_np"), for: .normal)
        up.setImage(icon("main_prev_frame_pr"), for: .highlighted)
        up.imageView?.contentMode = .scaleAspectFit
        up.addTarget(self, action: #selector(prevFrameTapped), for: .touchUpInside)
        up.isExclusiveTouch = false
        let down = UIButton(type: .custom)
        down.setImage(icon("main_next_frame_np"), for: .normal)
        down.setImage(icon("main_next_frame_pr"), for: .highlighted)
        down.imageView?.contentMode = .scaleAspectFit
        down.addTarget(self, action: #selector(nextFrameTapped), for: .touchUpInside)
        down.isExclusiveTouch = false

        frameStrip.onSelect = { [weak self] i in self?.run(["op": "select_frame", "index": i]) }
        for v in [up, down, frameStrip] as [UIView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            strip.addSubview(v)
        }
        let g = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            up.topAnchor.constraint(equalTo: g.topAnchor, constant: 8),
            up.centerXAnchor.constraint(equalTo: strip.centerXAnchor),
            up.widthAnchor.constraint(equalToConstant: 46),
            up.heightAnchor.constraint(equalToConstant: 38),
            down.bottomAnchor.constraint(equalTo: g.bottomAnchor, constant: -8),
            down.centerXAnchor.constraint(equalTo: strip.centerXAnchor),
            down.widthAnchor.constraint(equalToConstant: 46),
            down.heightAnchor.constraint(equalToConstant: 38),
            frameStrip.topAnchor.constraint(equalTo: up.bottomAnchor, constant: 6),
            frameStrip.bottomAnchor.constraint(equalTo: down.topAnchor, constant: -6),
            frameStrip.leadingAnchor.constraint(equalTo: strip.leadingAnchor),
            frameStrip.trailingAnchor.constraint(equalTo: strip.trailingAnchor)
        ])
    }

    private func buildCanvasOverlays() {
        canvas.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(canvas)

        infoLabel.translatesAutoresizingMaskIntoConstraints = false
        infoLabel.textColor = UIColor(white: 1, alpha: 0.75)
        infoLabel.font = .monospacedSystemFont(ofSize: 11, weight: .medium)
        infoLabel.numberOfLines = 2
        infoLabel.isUserInteractionEnabled = false
        canvas.addSubview(infoLabel)

        var cfg = UIButton.Configuration.filled()
        cfg.title = "Камера"
        cfg.baseBackgroundColor = UIColor(white: 0.25, alpha: 0.9)
        cfg.baseForegroundColor = .white
        cfg.cornerStyle = .capsule
        cfg.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 12, bottom: 6, trailing: 12)
        cameraChip.configuration = cfg
        cameraChip.translatesAutoresizingMaskIntoConstraints = false
        cameraChip.isExclusiveTouch = false
        cameraChip.addTarget(self, action: #selector(cameraToggled), for: .touchUpInside)
        canvas.addSubview(cameraChip)

        toastLabel.translatesAutoresizingMaskIntoConstraints = false
        toastLabel.textColor = .white
        toastLabel.backgroundColor = UIColor(white: 0, alpha: 0.8)
        toastLabel.font = .systemFont(ofSize: 14, weight: .semibold)
        toastLabel.textAlignment = .center
        toastLabel.numberOfLines = 2
        toastLabel.layer.cornerRadius = 10
        toastLabel.clipsToBounds = true
        toastLabel.alpha = 0
        toastLabel.isUserInteractionEnabled = false
        canvas.addSubview(toastLabel)

        NSLayoutConstraint.activate([
            infoLabel.topAnchor.constraint(equalTo: canvas.topAnchor, constant: 6),
            infoLabel.leadingAnchor.constraint(equalTo: canvas.leadingAnchor, constant: 10),
            infoLabel.trailingAnchor.constraint(lessThanOrEqualTo: cameraChip.leadingAnchor, constant: -8),
            cameraChip.topAnchor.constraint(equalTo: canvas.topAnchor, constant: 6),
            cameraChip.trailingAnchor.constraint(equalTo: canvas.trailingAnchor, constant: -10),
            toastLabel.centerXAnchor.constraint(equalTo: canvas.centerXAnchor),
            toastLabel.bottomAnchor.constraint(equalTo: canvas.bottomAnchor, constant: -14),
            toastLabel.widthAnchor.constraint(lessThanOrEqualTo: canvas.widthAnchor, constant: -40),
            toastLabel.heightAnchor.constraint(greaterThanOrEqualToConstant: 34)
        ])
    }

    private func layoutAll() {
        let g = view.safeAreaLayoutGuide
        panelWidth = panel.widthAnchor.constraint(equalToConstant: 0)
        NSLayoutConstraint.activate([
            rail.topAnchor.constraint(equalTo: view.topAnchor),
            rail.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            rail.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            rail.trailingAnchor.constraint(equalTo: g.leadingAnchor, constant: 80),

            panel.topAnchor.constraint(equalTo: view.topAnchor),
            panel.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            panel.leadingAnchor.constraint(equalTo: rail.trailingAnchor),
            panelWidth,

            strip.topAnchor.constraint(equalTo: view.topAnchor),
            strip.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            strip.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            strip.leadingAnchor.constraint(equalTo: g.trailingAnchor, constant: -64),

            canvas.topAnchor.constraint(equalTo: view.topAnchor),
            canvas.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            // Панель действий лежит **поверх** холста и больше не сжимает его:
            // раньше при открытии «РЕДАКТ.» холст становился на 96 точек уже,
            // сцена съезжала влево и правый край обрезался.
            canvas.leadingAnchor.constraint(equalTo: rail.trailingAnchor),
            canvas.trailingAnchor.constraint(equalTo: strip.leadingAnchor)
        ])
        view.bringSubviewToFront(panel)
    }

    // MARK: - Панель действий

    private func rebuildPanel() {
        panelStack.arrangedSubviews.forEach {
            panelStack.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }
        let hasUnit = canvas.selectedUnit != nil
        switch selectedTab {
        case .none:
            break
        case .props:
            if let u = canvas.selectedUnit {
                let header = UILabel()
                header.text = u
                header.numberOfLines = 4
                header.font = .systemFont(ofSize: 12, weight: .bold)
                header.textColor = .white
                header.textAlignment = .center
                header.backgroundColor = UIColor(red: 0.0, green: 0.74, blue: 0.5, alpha: 1)
                header.heightAnchor.constraint(greaterThanOrEqualToConstant: 56).isActive = true
                panelStack.addArrangedSubview(header)
                // Пункт 10: прозрачность — вертикальный ползунок вместо переключения
                // по кругу, плюс «во все кадры» для этого юнита.
                addOpacityBlock(u)
            } else {
                // Пункт 11: без выделения — список слоёв сцены в порядке отрисовки.
                addLayersList()
            }
            addPanelButton("ОТРАЗИТЬ", "props_flip", #selector(flipTapped), enabled: hasUnit)
            addPanelButton("КОПИР.", "props_copy", #selector(duplicateTapped), enabled: hasUnit)
            addPanelButton("ВЫШЕ", "props_up", #selector(layerUpTapped), enabled: hasUnit)
            addPanelButton("НИЖЕ", "props_down", #selector(layerDownTapped), enabled: hasUnit)
            addPanelButton("КАДРЫ ПРЕДМЕТА", "props_state", #selector(statesTapped), enabled: hasUnit)
            addPanelButton("ИНФО", "props_hint", #selector(infoTapped), enabled: hasUnit)
            addPanelButton("УДАЛИТЬ", "props_delete", #selector(delUnitTapped), enabled: hasUnit)
            addPanelButton("FBF", "props_state", #selector(fbfTapped), enabled: hasUnit)
            addPanelButton("TWEEN", "props_tween", #selector(tweenTapped), enabled: true)
            addPanelButton("ВЫДЕЛИТЬ", "props_lock_others", #selector(soonTapped), enabled: true)
            addPanelButton("ЕЩЁ", "props_numbers", #selector(moreTapped), enabled: true)
        case .frame:
            let canPaste = editor.state?.can_paste ?? false
            addPanelButton("ДОБАВИТЬ", "frame_ops_add", #selector(addFrameTapped), enabled: true)
            addPanelButton("УДАЛИТЬ", "frame_ops_del", #selector(delFrameTapped), enabled: (editor.state?.frames ?? 1) > 1)
            addPanelButton("КОПИРОВАТЬ", "frame_ops_copy", #selector(copyFrameTapped), enabled: true)
            addPanelButton("ВСТАВИТЬ", "frame_ops_paste", #selector(pasteFrameTapped), enabled: canPaste)
        }
        panelWidth.constant = selectedTab == .none ? 0 : (canvas.selectedUnit == nil ? 124 : 104)
    }

    private func addPanelButton(_ title: String, _ iconName: String, _ action: Selector, enabled: Bool) {
        let b = IconButton(title: title, icon: iconName, iconSize: 30, titleColor: .white, fontSize: 11)
        b.addTarget(self, action: action, for: .touchUpInside)
        b.isEnabled = enabled
        b.translatesAutoresizingMaskIntoConstraints = false
        b.heightAnchor.constraint(equalToConstant: 66).isActive = true
        panelStack.addArrangedSubview(b)
    }

    /// Вертикальный ползунок прозрачности + «во все кадры» (пункт 10).
    private func addOpacityBlock(_ name: String) {
        let alpha = editor.state?.units.first(where: { $0.name == name })?.alpha ?? 1
        let caption = panelCaption("ПРОЗР. \(Int(alpha * 100))%")
        opacityCaption = caption
        panelStack.addArrangedSubview(caption)

        let (holder, slider) = verticalSlider(min: 0, max: 1, value: Float(alpha))
        slider.addTarget(self, action: #selector(opacityChanged(_:)), for: .valueChanged)
        slider.addTarget(self, action: #selector(opacityCommitted(_:)), for: [.touchUpInside, .touchUpOutside, .touchCancel])
        panelStack.addArrangedSubview(holder)

        let applyAll = panelSmallButton("ВО ВСЕ КАДРЫ")
        applyAll.addAction(UIAction { [weak self, weak slider] _ in
            guard let self, let slider, let name = self.canvas.selectedUnit else { return }
            let r = self.editor.execExtra(["op": "set_alpha_all", "name": name, "alpha": Double(slider.value)])
            if r.ok {
                let n = (r.extra?["frames"] as? Int) ?? 0
                self.toast("Прозрачность во всех кадрах: \(n)")
            } else {
                self.toast(r.error ?? "не удалось применить ко всем кадрам")
            }
            self.canvas.reload()
            self.refreshUI()
        }, for: .touchUpInside)
        panelStack.addArrangedSubview(applyAll)
    }

    /// Слои сцены в порядке отрисовки (пункт 11): тап по строке выделяет юнит.
    private func addLayersList() {
        panelStack.addArrangedSubview(panelCaption("СЛОИ"))
        let layers = editor.layers(selected: canvas.selectedUnit)
        if layers.isEmpty {
            panelStack.addArrangedSubview(panelCaption("на кадре нет фигур"))
            return
        }
        // Сверху списка — верхний слой, как в списке слоёв оригинала.
        for layer in layers.reversed() {
            guard let name = layer["name"] as? String else { continue }
            let b = panelSmallButton(layerTitle(name))
            b.contentHorizontalAlignment = .leading
            b.addAction(UIAction { [weak self] _ in
                self?.canvas.selectUnit(name)
                self?.run(["op": "state"])
            }, for: .touchUpInside)
            panelStack.addArrangedSubview(b)
        }
    }

    private func layerTitle(_ name: String) -> String {
        // `vk.gr2:кот#2` → `кот#2`: в узкой колонке видно, что именно выбрано.
        let tail = name.split(separator: ":").last.map(String.init) ?? name
        return tail.count > 18 ? String(tail.prefix(17)) + "…" : tail
    }

    private func panelCaption(_ text: String) -> UILabel {
        let l = UILabel()
        l.text = text
        l.font = Palette.captionFont
        l.textColor = .white
        l.textAlignment = .center
        l.numberOfLines = 2
        l.adjustsFontSizeToFitWidth = true
        l.minimumScaleFactor = 0.7
        return l
    }

    private func panelSmallButton(_ title: String) -> UIButton {
        let b = UIButton(type: .system)
        b.setTitle(title, for: .normal)
        b.setTitleColor(.white, for: .normal)
        b.titleLabel?.font = Palette.captionFont
        b.titleLabel?.numberOfLines = 2
        b.titleLabel?.textAlignment = .center
        b.backgroundColor = UIColor(white: 1, alpha: 0.08)
        b.layer.cornerRadius = 6
        b.heightAnchor.constraint(greaterThanOrEqualToConstant: 32).isActive = true
        return b
    }

    /// Вертикальный слайдер: UISlider поворачиваем на 90°, ширину задаём по высоте.
    private func verticalSlider(min: Float, max: Float, value: Float) -> (UIView, UISlider) {
        let holder = UIView()
        holder.translatesAutoresizingMaskIntoConstraints = false
        let slider = UISlider()
        slider.translatesAutoresizingMaskIntoConstraints = false
        slider.minimumValue = min
        slider.maximumValue = max
        slider.value = value
        slider.transform = CGAffineTransform(rotationAngle: -.pi / 2)
        holder.addSubview(slider)
        NSLayoutConstraint.activate([
            holder.heightAnchor.constraint(equalToConstant: 104),
            slider.centerXAnchor.constraint(equalTo: holder.centerXAnchor),
            slider.centerYAnchor.constraint(equalTo: holder.centerYAnchor),
            slider.widthAnchor.constraint(equalToConstant: 96)
        ])
        return (holder, slider)
    }

    @objc private func opacityChanged(_ sender: UISlider) {
        // Пока палец на ползунке, только показываем значение: команду шлём по
        // отпусканию, иначе панель перестраивалась бы под пальцем.
        opacityCaption?.text = "ПРОЗР. \(Int(sender.value * 100))%"
    }

    @objc private func opacityCommitted(_ sender: UISlider) {
        guard let name = canvas.selectedUnit else { return }
        run(["op": "set_alpha", "name": name, "alpha": Double(sender.value)])
        toast("Прозрачность: \(Int(sender.value * 100))%")
    }

    // MARK: - Обновление интерфейса

    private func refreshUI() {
        guard let st = editor.state else { return }
        undoButton.isEnabled = st.can_undo
        insertButton.isSelected = false
        propsButton.isSelected = selectedTab == .props
        frameButton.isSelected = selectedTab == .frame
        frameStrip.count = st.frames
        frameStrip.current = st.current
        rebuildPanel()
        UIView.animate(withDuration: 0.15) { self.view.layoutIfNeeded() }
        var cfg = cameraChip.configuration
        cfg?.title = mode == .camera ? "Камера ✓" : "Камера"
        cfg?.baseBackgroundColor = mode == .camera ? UIColor.systemOrange : UIColor(white: 0.25, alpha: 0.9)
        cameraChip.configuration = cfg
        let unit = canvas.selectedUnit.map { " · \($0)" } ?? ""
        infoLabel.text = "\(st.name)\(st.dirty ? " •" : "")\nКадр \(st.current + 1)/\(st.frames)\(unit)"
    }

    private func toast(_ text: String) {
        toastLabel.text = "  \(text)  "
        toastLabel.layer.removeAllAnimations()
        toastLabel.alpha = 1
        UIView.animate(withDuration: 0.4, delay: 1.8, options: [.allowUserInteraction]) {
            self.toastLabel.alpha = 0
        }
    }

    // MARK: - Команды

    private func run(_ cmd: [String: Any]) {
        if canvas.isPlaying { canvas.stopPlayback() }
        let op = cmd["op"] as? String ?? "?"
        if let r = editor.exec(cmd) {
            if !r.ok {
                let why = r.error ?? "без причины"
                devLog(2, "editor", "Команда «\(op)» не выполнена: \(why)")
                toast(why)
            }
        } else {
            devLog(3, "editor", "Команда «\(op)» без ответа ядра")
            toast("Ядро не ответило, смотрите дев-лог")
        }
        canvas.reload()
        refreshUI()
    }

    private func withUnit(_ body: (String) -> Void) {
        if let u = canvas.selectedUnit {
            body(u)
        } else {
            toast("Выберите фигуру: коснитесь её точки или кости")
        }
    }

    @objc private func undoTapped() { run(["op": "undo"]) }
    @objc private func addFrameTapped() { run(["op": "add_frame"]) }
    @objc private func delFrameTapped() { run(["op": "delete_frame"]) }
    @objc private func copyFrameTapped() {
        run(["op": "copy_frame"])
        toast("Кадр скопирован")
    }
    @objc private func pasteFrameTapped() { run(["op": "paste_frame"]) }
    @objc private func soonTapped() { toast("Эта функция появится позже") }

    /// Покадровая анимация предмета (диапазон кадров, период 1–20, повтор).
    @objc private func fbfTapped() {
        guard let st = editor.state else { return }
        let sheet = FbfSheet(editor: editor,
                             currentFrame: st.current,
                             frames: st.frames,
                             selectedUnit: canvas.selectedUnit) { [weak self] in
            self?.canvas.reload()
            self?.refreshUI()
        }
        let host = UIHostingController(rootView: sheet)
        host.modalPresentationStyle = .formSheet
        present(host, animated: true)
    }

    /// Экран авто-твинов: диапазоны кадров со своей кривой, тряской и «колесом».
    @objc private func tweenTapped() {
        let sheet = TweenSheet(editor: editor,
                               currentFrame: editor.state?.current ?? 0,
                               selectedUnit: canvas.selectedUnit) { [weak self] in
            self?.canvas.reload()
            self?.refreshUI()
        }
        let host = UIHostingController(rootView: sheet)
        host.modalPresentationStyle = .formSheet
        present(host, animated: true)
    }
    @objc private func flipTapped() { withUnit { run(["op": "flip_unit", "name": $0]) } }
    @objc private func layerUpTapped() { withUnit { run(["op": "arrange_unit", "name": $0, "delta": 1]) } }
    @objc private func layerDownTapped() { withUnit { run(["op": "arrange_unit", "name": $0, "delta": -1]) } }

    @objc private func prevFrameTapped() {
        guard let st = editor.state, st.current > 0 else { return }
        run(["op": "select_frame", "index": st.current - 1])
    }

    @objc private func nextFrameTapped() {
        guard let st = editor.state, st.current + 1 < st.frames else { return }
        run(["op": "select_frame", "index": st.current + 1])
    }

    @objc private func duplicateTapped() {
        withUnit { name in
            run(["op": "duplicate_unit", "name": name])
        }
    }

    @objc private func delUnitTapped() {
        withUnit { name in
            canvas.selectUnit(nil)
            run(["op": "remove_unit", "name": name])
        }
    }

    @objc private func moreTapped() {
        let sheet = UIAlertController(title: nil, message: nil, preferredStyle: .actionSheet)
        sheet.addAction(UIAlertAction(title: "Фигура крупнее", style: .default) { [weak self] _ in
            self?.withUnit { self?.run(["op": "scale_unit", "name": $0, "k": 1.1]) }
        })
        sheet.addAction(UIAlertAction(title: "Фигура мельче", style: .default) { [weak self] _ in
            self?.withUnit { self?.run(["op": "scale_unit", "name": $0, "k": 1 / 1.1]) }
        })
        sheet.addAction(UIAlertAction(title: "Сбросить камеру кадра", style: .default) { [weak self] _ in
            self?.run(["op": "reset_camera"])
        })
        sheet.addAction(UIAlertAction(title: "Вписать сцену в экран", style: .default) { [weak self] _ in
            self?.canvas.fitScene()
        })
        // Пункт 8: служебные кости без картинок можно скрыть — они не рисуют ничего,
        // но мешают целиться пальцем в рабочие точки.
        let hidden = editor.state?.hide_service_bones ?? false
        sheet.addAction(UIAlertAction(title: hidden ? "Показать служебные кости" : "Скрыть служебные кости",
                                      style: .default) { [weak self] _ in
            guard let self else { return }
            _ = self.editor.exec(["op": "set_hide_service_bones", "hide": !hidden])
            self.canvas.reload()
            self.toast(!hidden ? "Служебные кости скрыты" : "Служебные кости показаны")
        })
        sheet.addAction(UIAlertAction(title: "Отмена", style: .cancel))
        present(sheet, animated: true)
    }

    // MARK: - Вкладки левой панели

    @objc private func propsTapped() {
        selectedTab = selectedTab == .props ? .none : .props
        refreshUI()
    }

    @objc private func frameTabTapped() {
        selectedTab = selectedTab == .frame ? .none : .frame
        refreshUI()
    }

    @objc private func playTapped() {
        if canvas.isPlaying {
            canvas.stopPlayback()
        } else {
            canvas.startPlayback()
            playButton.setTitle("СТОП")
        }
    }

    @objc private func insertTapped() {
        guard let st = editor.state else { return }
        if st.packs.isEmpty {
            toast("Нет паков. Импортируйте .atp на вкладке «Студия»")
            return
        }
        let picker = UnitPickerViewController(packs: st.packs, logoFor: { [weak self] name in
            self?.editor.packLogo(name).flatMap(UIImage.init(data:))
        }) { [weak self] pack, item in
            self?.run(["op": "add_unit", "pack": pack, "item": item])
            if let u = self?.editor.state?.units.last?.name {
                self?.canvas.selectUnit(u)
            }
        }
        present(UINavigationController(rootViewController: picker), animated: true)
    }

    @objc private func cameraToggled() {
        mode = mode == .camera ? .pose : .camera
        canvas.mode = mode
        refreshUI()
        if mode == .camera {
            toast("Камера: двигайте, щипком масштабируйте, двумя пальцами вращайте")
        }
    }

    // MARK: - Информация о предмете и его кадры

    @objc private func infoTapped() { withUnit { showInfo($0) } }
    @objc private func statesTapped() { withUnit { showStates($0) } }

    private func fmt(_ v: Double) -> String {
        String(format: "%.2f", v)
    }

    private func showInfo(_ unit: String) {
        let r = editor.execExtra(["op": "unit_info", "name": unit])
        guard r.ok, let x = r.extra else {
            toast(r.error ?? "Нет данных о предмете")
            return
        }
        let title = (x["item_name"] as? String) ?? (x["item"] as? String) ?? unit
        var lines: [String] = []
        let author = (x["author"] as? String) ?? ""
        lines.append("Автор: " + (author.isEmpty || author == "<no author>" ? "не указан" : author))
        let frames = (x["frames"] as? Int) ?? 1
        lines.append(frames > 1 ? "Кадров у предмета: \(frames) (есть варианты)" : "Кадров у предмета: 1 (вариантов нет)")
        let sd = (x["scale_default"] as? Double) ?? 1
        let sn = (x["scale_now"] as? Double) ?? 1
        lines.append("Масштаб по умолчанию: \(fmt(sd)) (сейчас \(fmt(sn)))")
        let human = (x["pack_human"] as? String) ?? ""
        let pack = (x["pack"] as? String) ?? ""
        let set = (x["set"] as? String) ?? ""
        lines.append("Набор: " + (human.isEmpty ? pack : "\(human) (\(pack))") + (set.isEmpty ? "" : " · \(set)"))
        if (x["found"] as? Bool) != true {
            lines.append("Модель не найдена ни в сцене, ни в паках")
        }
        let alert = UIAlertController(title: title, message: lines.joined(separator: "\n"), preferredStyle: .alert)
        if frames > 1 {
            alert.addAction(UIAlertAction(title: "Кадры предмета", style: .default) { [weak self] _ in
                self?.showStates(unit)
            })
        }
        alert.addAction(UIAlertAction(title: "Закрыть", style: .cancel))
        present(alert, animated: true)
    }

    private func showStates(_ unit: String) {
        let r = editor.execExtra(["op": "unit_info", "name": unit])
        guard r.ok, let x = r.extra, let states = x["states"] as? [Int], !states.isEmpty else {
            toast("У предмета нет кадров")
            return
        }
        if states.count == 1 {
            toast("У этого предмета один кадр")
            return
        }
        let current = (x["state"] as? Int) ?? 0
        let sheet = UIAlertController(title: "Кадры предмета", message: nil, preferredStyle: .actionSheet)
        for (i, s) in states.enumerated() {
            let mark = s == current ? " ✓" : ""
            sheet.addAction(UIAlertAction(title: "Кадр \(i + 1)\(mark)", style: .default) { [weak self] _ in
                self?.run(["op": "set_state", "name": unit, "state": s])
            })
        }
        sheet.addAction(UIAlertAction(title: "Отмена", style: .cancel))
        present(sheet, animated: true)
    }

    // MARK: - Главное меню (гамбургер)

    @objc private func menuTapped() {
        if drawer != nil {
            closeDrawer()
            return
        }
        let dim = UIControl()
        dim.backgroundColor = UIColor(white: 0, alpha: 0.35)
        dim.addTarget(self, action: #selector(closeDrawer), for: .touchUpInside)
        dim.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(dim)

        let box = UIView()
        box.backgroundColor = UIColor(red: 0.14, green: 0.14, blue: 0.2, alpha: 1)
        box.translatesAutoresizingMaskIntoConstraints = false
        dim.addSubview(box)

        let items: [(String, String, Selector)] = [
            ("СОХРАНИТЬ ПРОЕКТ", "side_save", #selector(drawerSave)),
            ("ЭКСПОРТ", "side_export", #selector(drawerSoon)),
            ("СОЗДАТЬ ПРЕДМЕТ", "side_constr", #selector(drawerSoon)),
            ("РЕД. СЦЕНУ", "side_edit", #selector(drawerRename)),
            ("АУДИО", "side_audio", #selector(drawerSoon)),
            ("ФОН", "side_bg", #selector(drawerSoon)),
            ("КАМЕРА", "side_camera", #selector(drawerCamera)),
            ("ЭФФЕКТЫ", "side_tune", #selector(drawerSoon)),
            ("ДЕВ-ЛОГ", "props_hint", #selector(drawerDevLog)),
            ("ВЫЙТИ", "props_close", #selector(drawerExit))
        ]
        let stack = UIStackView()
        stack.axis = .vertical
        stack.spacing = 0
        stack.translatesAutoresizingMaskIntoConstraints = false
        for (title, iconName, action) in items {
            var cfg = UIButton.Configuration.plain()
            cfg.title = title
            cfg.image = icon(iconName)
            cfg.imagePlacement = .leading
            cfg.imagePadding = 14
            cfg.baseForegroundColor = .white
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16)
            let b = UIButton(configuration: cfg)
            b.contentHorizontalAlignment = .leading
            b.addTarget(self, action: action, for: .touchUpInside)
            b.heightAnchor.constraint(equalToConstant: 40).isActive = true
            stack.addArrangedSubview(b)
        }
        box.addSubview(stack)
        let g = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            dim.topAnchor.constraint(equalTo: view.topAnchor),
            dim.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            dim.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            dim.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            box.topAnchor.constraint(equalTo: view.topAnchor),
            box.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            box.leadingAnchor.constraint(equalTo: rail.trailingAnchor),
            box.widthAnchor.constraint(equalToConstant: 250),
            stack.topAnchor.constraint(equalTo: g.topAnchor, constant: 8),
            stack.leadingAnchor.constraint(equalTo: box.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: box.trailingAnchor)
        ])
        drawer = dim
    }

    @objc private func closeDrawer() {
        drawer?.removeFromSuperview()
        drawer = nil
    }

    @objc private func drawerSave() {
        closeDrawer()
        if saveScene() { toast("Сохранено") }
    }

    @objc private func drawerSoon() {
        closeDrawer()
        toast("Эта функция появится позже")
    }

    /// Дев-лог прямо из редактора: удобно посмотреть, что происходит, не выходя из сцены.
    @objc private func drawerDevLog() {
        closeDrawer()
        let host = UIHostingController(rootView: DevLogView())
        present(host, animated: true)
    }

    @objc private func drawerCamera() {
        closeDrawer()
        cameraToggled()
    }

    @objc private func drawerExit() {
        closeDrawer()
        closeTapped()
    }

    @objc private func drawerRename() {
        closeDrawer()
        let alert = UIAlertController(title: "Название сцены", message: nil, preferredStyle: .alert)
        alert.addTextField { $0.text = self.editor.state?.name }
        alert.addAction(UIAlertAction(title: "Отмена", style: .cancel))
        alert.addAction(UIAlertAction(title: "Готово", style: .default) { [weak self] _ in
            guard let self = self, let t = alert.textFields?.first?.text else { return }
            self.run(["op": "rename", "name": t])
        })
        present(alert, animated: true)
    }

    // MARK: - Сохранение и выход

    @discardableResult
    private func saveScene() -> Bool {
        guard let data = editor.save() else {
            toast("Не удалось сохранить")
            return false
        }
        do {
            try FileManager.default.createDirectory(at: fileURL.deletingLastPathComponent(),
                                                    withIntermediateDirectories: true)
            try data.write(to: fileURL, options: .atomic)
            editor.refreshState()
            refreshUI()
            devLog(1, "editor", "Сцена сохранена: \(fileURL.lastPathComponent), \(data.count) байт")
            return true
        } catch {
            devLog(3, "editor", "Запись файла не удалась: \(error.localizedDescription)")
            toast("Не удалось записать файл")
            return false
        }
    }

    @objc private func autosave() {
        if editor.state?.dirty == true { saveScene() }
    }

    private func closeTapped() {
        canvas.stopPlayback()
        guard editor.state?.dirty == true else {
            onClose?()
            return
        }
        let alert = UIAlertController(title: "Сохранить изменения?", message: nil, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "Сохранить и выйти", style: .default) { [weak self] _ in
            if self?.saveScene() == true { self?.onClose?() }
        })
        alert.addAction(UIAlertAction(title: "Выйти без сохранения", style: .destructive) { [weak self] _ in
            self?.onClose?()
        })
        alert.addAction(UIAlertAction(title: "Отмена", style: .cancel))
        present(alert, animated: true)
    }

    // MARK: - SceneCanvasDelegate

    func canvasDidEdit() {
        editor.refreshState()
        refreshUI()
    }

    func canvasSelectionChanged(_ unit: String?) {
        if let unit = unit {
            devLog(0, "editor", "Выбран предмет: \(unit), память \(Diagnostics.usedMemoryMB()) МБ")
        }
        refreshUI()
    }

    func canvasPlaybackFrame(key: Int) {
        frameStrip.current = key
    }

    func canvasPlaybackStopped() {
        playButton.setTitle("ПУСК")
        refreshUI()
    }

    func canvasLongPress(unit: String) {
        showInfo(unit)
    }
}