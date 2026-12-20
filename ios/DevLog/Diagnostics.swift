import Foundation
import UIKit

// Обработчики аварий объявлены на уровне файла: C не умеет вызывать замыкания,
// которые что-то захватывают, поэтому внутри `Diagnostics` их держать нельзя.
private var crashFD: Int32 = -1

private func crashWrite(_ text: String) {
    guard crashFD >= 0, let data = text.data(using: .utf8) else { return }
    data.withUnsafeBytes { raw in
        if let base = raw.baseAddress { _ = write(crashFD, base, raw.count) }
    }
    fsync(crashFD)
}

/// Необработанное исключение (Swift/ObjC). Здесь можно выделять память — это не сигнал.
private func handleException(_ ex: NSException) {
    let text = "ИСКЛЮЧЕНИЕ \(ex.name.rawValue): \(ex.reason ?? "без причины")\n"
        + ex.callStackSymbols.joined(separator: "\n") + "\n\n"
    crashWrite(text)
}

/// Сигнал (SEGV, ABRT, …). Только минимум действий, без выделения памяти.
private func handleSignal(_ sig: Int32) {
    if crashFD >= 0 {
        ("АВАРИЯ " as StaticString).withUTF8Buffer { buf in
            if let base = buf.baseAddress { _ = write(crashFD, base, buf.count) }
        }
        let name: StaticString
        switch sig {
        case SIGABRT: name = "SIGABRT"
        case SIGSEGV: name = "SIGSEGV"
        case SIGBUS: name = "SIGBUS"
        case SIGILL: name = "SIGILL"
        case SIGFPE: name = "SIGFPE"
        case SIGTRAP: name = "SIGTRAP"
        default: name = "СИГНАЛ"
        }
        name.withUTF8Buffer { buf in
            if let base = buf.baseAddress { _ = write(crashFD, base, buf.count) }
        }
        ("\n" as StaticString).withUTF8Buffer { buf in
            if let base = buf.baseAddress { _ = write(crashFD, base, buf.count) }
        }
        fsync(crashFD)
    }
    // Возвращаем системный обработчик, чтобы система сделала обычный отчёт о падении.
    signal(sig, SIG_DFL)
    raise(sig)
}

/// Журнал на диске и перехват аварий.
///
/// Зачем: если приложение падает на устройстве, лог в памяти исчезает вместе с ним.
/// Поэтому всё пишется в файл `Documents/DevLog/app.log` (его видно в приложении «Файлы»,
/// а на экране «Дев-лог» есть кнопка «Поделиться файлом»). Аварийные сигналы и
/// необработанные исключения дописываются в `crash.log` — по нему видно, что случилось.
enum Diagnostics {
    static var dir: URL {
        let d = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("DevLog", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }

    static var logURL: URL { dir.appendingPathComponent("app.log") }
    static var crashURL: URL { dir.appendingPathComponent("crash.log") }

    /// Размер файлов журнала в килобайтах (0 — файла нет).
    static func fileSizes() -> (log: Int, crash: Int) {
        func kb(_ u: URL) -> Int {
            let size = (try? FileManager.default.attributesOfItem(atPath: u.path)[.size] as? NSNumber)?.intValue ?? 0
            return size / 1024
        }
        return (kb(logURL), kb(crashURL))
    }

    /// Вызывается один раз при запуске, до первых записей в журнал.
    static func start() {
        if dc_log_set_file(logURL.path) {
            devLog(1, "app", "Журнал пишется в файл: \(logURL.path)")
        }
        openCrashFile()
        installCrashHandlers()
        logEnvironment()
        NotificationCenter.default.addObserver(forName: UIApplication.didReceiveMemoryWarningNotification,
                                               object: nil, queue: .main) { _ in
            devLog(2, "memory", "Система просит освободить память: занято \(usedMemoryMB()) МБ")
        }
        NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification,
                                               object: nil, queue: .main) { _ in
            devLog(1, "app", "Уход в фон, занято \(usedMemoryMB()) МБ")
        }
    }

    /// Сколько памяти занимает приложение, МБ.
    static func usedMemoryMB() -> Int {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return -1 }
        return Int(info.phys_footprint / 1048576)
    }

    /// Версия, устройство, память. Полезно, когда присылают лог с чужого телефона.
    static func logEnvironment() {
        let b = Bundle.main
        let version = b.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"
        let build = b.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "?"
        let device = UIDevice.current
        let screen = UIScreen.main.bounds.size
        let free = (try? FileManager.default.attributesOfFileSystem(forPath: NSHomeDirectory())[.systemFreeSize] as? NSNumber)?.intValue ?? 0
        devLog(1, "app", "Запуск \(version) (\(build)) на \(device.model) \(device.systemName) \(device.systemVersion)")
        devLog(1, "app", "Экран \(Int(screen.width))×\(Int(screen.height)) @\(UIScreen.main.scale)x, свободно \(free / 1048576) МБ, занято \(usedMemoryMB()) МБ")
    }

    // ----- аварии -----

    private static func openCrashFile() {
        crashFD = open(crashURL.path, O_WRONLY | O_CREAT | O_APPEND, 0o644)
        if crashFD < 0 { devLog(2, "crash", "Файл аварий не открыт: \(crashURL.path)") }
    }

    private static func installCrashHandlers() {
        // Функции без контекста: C-указатели на них формируются без замыканий.
        NSSetUncaughtExceptionHandler(handleException)
        for sig in [SIGABRT, SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP] {
            signal(sig, handleSignal)
        }
    }
}
