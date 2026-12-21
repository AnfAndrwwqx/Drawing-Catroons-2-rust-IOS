import UIKit

/// Список моделей из паков для добавления на сцену.
///
/// Пункт 4 списка доработок: у каждого пака — логотип из самого `.atp`,
/// название и автор мелким шрифтом. Если логотипа нет — нейтральная заглушка,
/// если автор не указан — подпись «автор не указан».
final class UnitPickerViewController: UITableViewController, UISearchResultsUpdating {
    private let packs: [PackInfo]
    private var shown: [PackInfo]
    private let onPick: (String, String) -> Void
    /// Логотип пака (nil — нет картинки, покажем заглушку).
    private let logoFor: (String) -> UIImage?
    private var logoCache: [String: UIImage?] = [:]

    init(packs: [PackInfo], logoFor: @escaping (String) -> UIImage? = { _ in nil },
         onPick: @escaping (String, String) -> Void) {
        let nonEmpty = packs.filter { !$0.items.isEmpty }
        self.packs = nonEmpty
        self.shown = nonEmpty
        self.logoFor = logoFor
        self.onPick = onPick
        super.init(style: .insetGrouped)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) не используется")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Добавить фигуру"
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
                return items.isEmpty ? nil : PackInfo(name: p.name, human_name: p.human_name,
                                                      author: p.author, has_logo: p.has_logo, items: items)
            }
        }
        tableView.reloadData()
    }

    override func numberOfSections(in tableView: UITableView) -> Int { shown.count }

    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        // Заголовок рисует свой view (с логотипом), поэтому системный пустой.
        nil
    }

    override func tableView(_ tableView: UITableView, viewForHeaderInSection section: Int) -> UIView? {
        let p = shown[section]
        let view = UIView()
        let logo = UIImageView()
        logo.translatesAutoresizingMaskIntoConstraints = false
        logo.contentMode = .scaleAspectFit
        logo.layer.cornerRadius = 8
        logo.clipsToBounds = true
        logo.image = logoImage(p)
        logo.tintColor = .secondaryLabel
        view.addSubview(logo)

        let title = UILabel()
        title.translatesAutoresizingMaskIntoConstraints = false
        title.text = p.human_name.isEmpty ? p.name : p.human_name
        title.font = Palette.headerFont
        title.textColor = .label
        title.adjustsFontSizeToFitWidth = true
        title.minimumScaleFactor = 0.7
        view.addSubview(title)

        let subtitle = UILabel()
        subtitle.translatesAutoresizingMaskIntoConstraints = false
        let author = (p.author ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        subtitle.text = author.isEmpty ? "автор не указан" : author
        subtitle.font = Palette.captionFont
        subtitle.textColor = .secondaryLabel
        subtitle.adjustsFontSizeToFitWidth = true
        subtitle.minimumScaleFactor = 0.7
        view.addSubview(subtitle)

        NSLayoutConstraint.activate([
            logo.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            logo.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            logo.widthAnchor.constraint(equalToConstant: 32),
            logo.heightAnchor.constraint(equalToConstant: 32),
            title.leadingAnchor.constraint(equalTo: logo.trailingAnchor, constant: 10),
            title.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -16),
            title.topAnchor.constraint(equalTo: view.topAnchor, constant: 4),
            subtitle.leadingAnchor.constraint(equalTo: title.leadingAnchor),
            subtitle.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -16),
            subtitle.topAnchor.constraint(equalTo: title.bottomAnchor, constant: 1),
            subtitle.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -4)
        ])
        return view
    }

    override func tableView(_ tableView: UITableView, heightForHeaderInSection section: Int) -> CGFloat { 46 }

    /// Логотип пака или нейтральная заглушка, если картинки нет.
    private func logoImage(_ p: PackInfo) -> UIImage? {
        if let cached = logoCache[p.name] { return cached ?? placeholder() }
        let img = (p.has_logo ?? false) ? logoFor(p.name) : nil
        logoCache[p.name] = img
        if let img { return img }
        return placeholder()
    }

    private func placeholder() -> UIImage? {
        guard let img = UIImage(systemName: "shippingbox",
                                withConfiguration: UIImage.SymbolConfiguration(pointSize: 22, weight: .regular)) else {
            return nil
        }
        return img.withRenderingMode(.alwaysTemplate)
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        shown[section].items.count
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "cell", for: indexPath)
        var content = cell.defaultContentConfiguration()
        content.text = shown[indexPath.section].items[indexPath.row].sname
        content.textProperties.font = Palette.bodyFont
        cell.contentConfiguration = content
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        let p = shown[indexPath.section]
        let item = p.items[indexPath.row]
        dismiss(animated: true) { [onPick] in onPick(p.name, item.sname) }
    }
}
