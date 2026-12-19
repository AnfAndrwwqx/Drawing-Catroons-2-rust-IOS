import UIKit

/// Экран редактора: холст по центру, сверху панель кнопок, снизу лента кадров.
/// Кнопки и холст — отдельные вью, поэтому одним пальцем можно жать кнопку, а другим двигать холст.
final class EditorViewController: UIViewController, CanvasDelegate {
    private let editor: Editor
    private let fileURL: URL
    var onClose: (() -> Void)?

    private let canvas = CanvasView(frame: .zero)
    private let topBar = UIScrollView()
    private let topStack = UIStackView()
    private let frameBar = UIScrollView()
    private let frameStack = UIStackView()
    private let infoLabel = UILabel()
    private let toastLabel = UILabel()

    private var buttons: [String: UIButton] = [:]
    private var frameButtons: [UIButton] = []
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

    // MARK: - Сборка экрана

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        view.isMultipleTouchEnabled = true

        canvas.translatesAutoresizingMaskIntoConstraints = false
        canvas.delegate = self
        view.addSubview(canvas)

        for s in [topBar, frameBar] {
            s.translatesAutoresizingMaskIntoConstraints = false
            s.showsHorizontalScrollIndicator = false
            s.backgroundColor = UIColor(white: 0.1, alpha: 1)
            s.delaysContentTouches = false
            view.addSubview(s)
        }
        for st in [topStack, frameStack] {
            st.translatesAutoresizingMaskIntoConstraints = false
            st.axis = .horizontal
            st.spacing = 6
            st.alignment = .center
        }
        topBar.addSubview(topStack)
        frameBar.addSubview(frameStack)

        infoLabel.translatesAutoresizingMaskIntoConstraints = false
        infoLabel.textColor = UIColor(white: 1, alpha: 0.8)
        infoLabel.font = .monospacedSystemFont(ofSize: 12, weight: .medium)
        infoLabel.numberOfLines = 2
        infoLabel.isUserInteractionEnabled = false
        view.addSubview(infoLabel)

        toastLabel.translatesAutoresizingMaskIntoConstraints = false
        toastLabel.textColor = .white
        toastLabel.backgroundColor = UIColor(white: 0, alpha: 0.8)
        toastLabel.font = .systemFont(ofSize: 15, weight: .semibold)
        toastLabel.textAlignment = .center
        toastLabel.numberOfLines = 2
        toastLabel.layer.cornerRadius = 10
        toastLabel.clipsToBounds = true
        toastLabel.alpha = 0
        toastLabel.isUserInteractionEnabled = false
        view.addSubview(toastLabel)

        let g = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            topBar.topAnchor.constraint(equalTo: g.topAnchor),
            topBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            topBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            topBar.heightAnchor.constraint(equalToConstant: 56),

            frameBar.bottomAnchor.constraint(equalTo: g.bottomAnchor),
            frameBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            frameBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            frameBar.heightAnchor.constraint(equalToConstant: 56),

            canvas.topAnchor.constraint(equalTo: topBar.bottomAnchor),
            canvas.bottomAnchor.constraint(equalTo: frameBar.topAnchor),
            canvas.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            canvas.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            topStack.topAnchor.constraint(equalTo: topBar.contentLayoutGuide.topAnchor, constant: 6),
            topStack.bottomAnchor.constraint(equalTo: topBar.contentLayoutGuide.bottomAnchor, constant: -6),
            topStack.leadingAnchor.constraint(equalTo: topBar.contentLayoutGuide.leadingAnchor, constant: 8),
            topStack.trailingAnchor.constraint(equalTo: topBar.contentLayoutGuide.trailingAnchor, constant: -8),
            topStack.heightAnchor.constraint(equalTo: topBar.frameLayoutGuide.heightAnchor, constant: -12),

            frameStack.topAnchor.constraint(equalTo: frameBar.contentLayoutGuide.topAnchor, constant: 6),
            frameStack.bottomAnchor.constraint(equalTo: frameBar.contentLayoutGuide.bottomAnchor, constant: -6),
            frameStack.leadingAnchor.constraint(equalTo: frameBar.contentLayoutGuide.leadingAnchor, constant: 8),
            frameStack.trailingAnchor.constraint(equalTo: frameBar.contentLayoutGuide.trailingAnchor, constant: -8),
            frameStack.heightAnchor.constraint(equalTo: frameBar.frameLayoutGuide.heightAnchor, constant: -12),

            infoLabel.topAnchor.constraint(equalTo: canvas.topAnchor, constant: 6),
            infoLabel.leadingAnchor.constraint(equalTo: canvas.leadingAnchor, constant: 10),
            infoLabel.trailingAnchor.constraint(lessThanOrEqualTo: canvas.trailingAnchor, constant: -10),

            toastLabel.centerXAnchor.constraint(equalTo: canvas.centerXAnchor),
            toastLabel.bottomAnchor.constraint(equalTo: canvas.bottomAnchor, constant: -16),
            toastLabel.widthAnchor.constraint(lessThanOrEqualTo: canvas.widthAnchor, constant: -40),
            toastLabel.heightAnchor.constraint(greaterThanOrEqualToConstant: 36)
        ])

        buildTopBar()
        canvas.editor = editor
        refreshUI()

        NotificationCenter.default.addObserver(self, selector: #selector(autosave),
                                               name: UIApplication.willResignActiveNotification, object: nil)
        devLog(1, "editor", "Экран редактора открыт: \(fileURL.lastPathComponent)")
    }

    private func makeButton(_ id: String, _ title: String, _ action: Selector) {
        var config = UIButton.Configuration.tinted()
        config.title = title
        config.contentInsets = NSDirectionalEdgeInsets(top: 8, leading: 12, bottom: 8, trailing: 12)
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { c in
            var c = c
            c.font = UIFont.systemFont(ofSize: 15, weight: .semibold)
            return c
        }
        let b = UIButton(configuration: config)
        b.addTarget(self, action: action, for: .touchUpInside)
        b.isExclusiveTouch = false
        buttons[id] = b
        topStack.addArrangedSubview(b)
    }

    private func buildTopBar() {
        makeButton("close", "‹ Выход", #selector(closeTapped))
        makeButton("save", "Сохранить", #selector(saveTapped))
        makeButton("undo", "↩︎", #selector(undoTapped))
        makeButton("redo", "↪︎", #selector(redoTapped))
        makeButton("play", "▶︎ Пуск", #selector(playTapped))
        makeButton("pose", "Поза", #selector(poseTapped))
        makeButton("camera", "Камера", #selector(cameraTapped))
        makeButton("addFrame", "+ Кадр", #selector(addFrameTapped))
        makeButton("delFrame", "− Кадр", #selector(delFrameTapped))
        makeButton("addUnit", "+ Юнит", #selector(addUnitTapped))
        makeButton("delUnit", "− Юнит", #selector(delUnitTapped))
        makeButton("flip", "Зеркало", #selector(flipTapped))
        makeButton("bigger", "Больше", #selector(biggerTapped))
        makeButton("smaller", "Меньше", #selector(smallerTapped))
        makeButton("up", "Слой ↑", #selector(layerUpTapped))
        makeButton("down", "Слой ↓", #selector(layerDownTapped))
        makeButton("fade", "Прозрачность", #selector(fadeTapped))
        makeButton("resetCam", "Сброс камеры", #selector(resetCameraTapped))
        makeButton("fit", "Вписать", #selector(fitTapped))
        makeButton("rename", "Название", #selector(renameTapped))
    }

    // MARK: - Обновление интерфейса

    private func refreshUI() {
        guard let st = editor.state else { return }
        setStyle("undo", enabled: st.can_undo)
        setStyle("redo", enabled: st.can_redo)
        setStyle("pose", selected: mode == .pose)
        setStyle("camera", selected: mode == .camera)
        let hasUnit = canvas.selectedUnit != nil
        for id in ["delUnit", "flip", "bigger", "smaller", "up", "down", "fade"] {
            setStyle(id, enabled: hasUnit && !canvas.isPlaying)
        }
        rebuildFrameStrip(st)
        let unit = canvas.selectedUnit.map { " · юнит: \($0)" } ?? ""
        let modeName = mode == .pose ? "Поза" : "Камера"
        infoLabel.text = "\(st.name)\(st.dirty ? " •" : "")\nКадр \(st.current + 1) из \(st.frames) · \(modeName)\(unit)"
    }

    private func setStyle(_ id: String, selected: Bool? = nil, enabled: Bool? = nil) {
        guard let b = buttons[id] else { return }
        if let e = enabled { b.isEnabled = e }
        if let s = selected {
            var c = b.configuration
            c?.baseBackgroundColor = s ? .systemBlue : .systemGray
            c?.baseForegroundColor = s ? .white : nil
            b.configuration = c
        }
    }

    private func rebuildFrameStrip(_ st: EditorState) {
        if frameButtons.count != st.frames {
            frameButtons.forEach { $0.removeFromSuperview() }
            frameButtons.removeAll()
            for i in 0..<st.frames {
                var config = UIButton.Configuration.tinted()
                config.title = "\(i + 1)"
                config.contentInsets = NSDirectionalEdgeInsets(top: 8, leading: 14, bottom: 8, trailing: 14)
                let b = UIButton(configuration: config)
                b.tag = i
                b.addTarget(self, action: #selector(frameTapped(_:)), for: .touchUpInside)
                b.isExclusiveTouch = false
                frameStack.addArrangedSubview(b)
                frameButtons.append(b)
            }
        }
        for (i, b) in frameButtons.enumerated() {
            var c = b.configuration
            let sel = i == st.current
            c?.baseBackgroundColor = sel ? .systemOrange : .systemGray
            c?.baseForegroundColor = sel ? .white : nil
            b.configuration = c
        }
        if st.current < frameButtons.count {
            let r = frameButtons[st.current].convert(frameButtons[st.current].bounds, to: frameBar)
            frameBar.scrollRectToVisible(r.insetBy(dx: -60, dy: 0), animated: false)
        }
    }

    private func toast(_ text: String) {
        toastLabel.text = "  \(text)  "
        toastLabel.layer.removeAllAnimations()
        toastLabel.alpha = 1
        UIView.animate(withDuration: 0.4, delay: 1.6, options: [.allowUserInteraction]) {
            self.toastLabel.alpha = 0
        }
    }

    // MARK: - Команды

    private func run(_ cmd: [String: Any]) {
        if canvas.isPlaying { canvas.stopPlayback() }
        if let r = editor.exec(cmd), !r.ok {
            toast(r.error ?? "Не получилось")
        }
        canvas.reload()
        refreshUI()
    }

    private func withUnit(_ body: (String) -> Void) {
        if let u = canvas.selectedUnit {
            body(u)
        } else {
            toast("Выберите юнит: коснитесь его точки")
        }
    }

    @objc private func frameTapped(_ b: UIButton) { run(["op": "select_frame", "index": b.tag]) }
    @objc private func undoTapped() { run(["op": "undo"]) }
    @objc private func redoTapped() { run(["op": "redo"]) }
    @objc private func addFrameTapped() { run(["op": "add_frame"]) }
    @objc private func delFrameTapped() { run(["op": "delete_frame"]) }
    @objc private func resetCameraTapped() { run(["op": "reset_camera"]) }
    @objc private func fitTapped() { canvas.fitScene() }
    @objc private func flipTapped() { withUnit { run(["op": "flip_unit", "name": $0]) } }
    @objc private func biggerTapped() { withUnit { run(["op": "scale_unit", "name": $0, "k": 1.1]) } }
    @objc private func smallerTapped() { withUnit { run(["op": "scale_unit", "name": $0, "k": 1 / 1.1]) } }
    @objc private func layerUpTapped() { withUnit { run(["op": "arrange_unit", "name": $0, "delta": 1]) } }
    @objc private func layerDownTapped() { withUnit { run(["op": "arrange_unit", "name": $0, "delta": -1]) } }

    @objc private func fadeTapped() {
        withUnit { name in
            let current = editor.state?.units.first(where: { $0.name == name })?.alpha ?? 1
            let next: Double = current > 0.9 ? 0.5 : (current > 0.4 ? 0.0 : 1.0)
            run(["op": "set_alpha", "name": name, "alpha": next])
        }
    }

    @objc private func delUnitTapped() {
        withUnit { name in
            canvas.selectUnit(nil)
            run(["op": "remove_unit", "name": name])
        }
    }

    @objc private func poseTapped() {
        mode = .pose
        canvas.mode = .pose
        refreshUI()
    }

    @objc private func cameraTapped() {
        mode = .camera
        canvas.mode = .camera
        refreshUI()
        toast("Камера: двигайте, щипком масштабируйте, двумя пальцами вращайте")
    }

    @objc private func playTapped() {
        if canvas.isPlaying {
            canvas.stopPlayback()
        } else {
            canvas.startPlayback()
            buttons["play"]?.configuration?.title = "■ Стоп"
            refreshUI()
        }
    }

    @objc private func addUnitTapped() {
        guard let st = editor.state else { return }
        if st.packs.isEmpty {
            toast("Нет паков. Импортируйте .atp на вкладке «Студия»")
            return
        }
        let picker = UnitPickerViewController(packs: st.packs) { [weak self] pack, item in
            self?.run(["op": "add_unit", "pack": pack, "item": item])
        }
        let nav = UINavigationController(rootViewController: picker)
        present(nav, animated: true)
    }

    @objc private func renameTapped() {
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

    @objc private func saveTapped() {
        if saveScene() { toast("Сохранено") }
    }

    @objc private func autosave() {
        if editor.state?.dirty == true { saveScene() }
    }

    @objc private func closeTapped() {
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

    // MARK: - CanvasDelegate

    func canvasDidEdit() {
        editor.refreshState()
        refreshUI()
    }

    func canvasSelectionChanged(_ unit: String?) {
        refreshUI()
    }

    func canvasPlaybackFrame(key: Int) {
        guard key < frameButtons.count, let st = editor.state else { return }
        for (i, b) in frameButtons.enumerated() {
            var c = b.configuration
            c?.baseBackgroundColor = i == key ? .systemOrange : .systemGray
            c?.baseForegroundColor = i == key ? .white : nil
            b.configuration = c
        }
        _ = st
    }

    func canvasPlaybackStopped() {
        buttons["play"]?.configuration?.title = "▶︎ Пуск"
        refreshUI()
    }
}

/// Список моделей из паков для добавления на сцену.
final class UnitPickerViewController: UITableViewController, UISearchResultsUpdating {
    private let packs: [PackInfo]
    private var shown: [PackInfo]
    private let onPick: (String, String) -> Void

    init(packs: [PackInfo], onPick: @escaping (String, String) -> Void) {
        let nonEmpty = packs.filter { !$0.items.isEmpty }
        self.packs = nonEmpty
        self.shown = nonEmpty
        self.onPick = onPick
        super.init(style: .insetGrouped)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Добавить юнит"
        navigationItem.rightBarButtonItem = UIBarButtonItem(title: "Закрыть", style: .done, target: self,
                                                            action: #selector(close))
        let search = UISearchController(searchResultsController: nil)
        search.searchResultsUpdater = self
        search.obscuresBackgroundDuringPresentation = false
        navigationItem.searchController = search
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "cell")
    }

    @objc private func close() { dismiss(animated: true) }

    func updateSearchResults(for searchController: UISearchController) {
        let q = (searchController.searchBar.text ?? "").trimmingCharacters(in: .whitespaces).lowercased()
        if q.isEmpty {
            shown = packs
        } else {
            shown = packs.compactMap { p in
                let items = p.items.filter { $0.fullname.lowercased().contains(q) }
                return items.isEmpty ? nil : PackInfo(name: p.name, human_name: p.human_name, items: items)
            }
        }
        tableView.reloadData()
    }

    override func numberOfSections(in tableView: UITableView) -> Int { shown.count }

    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        let p = shown[section]
        return p.human_name.isEmpty ? p.name : "\(p.human_name) (\(p.name))"
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        shown[section].items.count
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "cell", for: indexPath)
        var content = cell.defaultContentConfiguration()
        content.text = shown[indexPath.section].items[indexPath.row].sname
        cell.contentConfiguration = content
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        let p = shown[indexPath.section]
        let item = p.items[indexPath.row]
        dismiss(animated: true) { [onPick] in onPick(p.name, item.sname) }
    }
}
