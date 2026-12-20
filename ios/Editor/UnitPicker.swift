import UIKit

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
