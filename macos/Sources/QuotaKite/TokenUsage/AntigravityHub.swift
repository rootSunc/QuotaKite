import Foundation

/// One local, read-only connection per scan. Never start the desktop app.
final class AntigravityHub: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    private let port: Int
    private let csrf: String
    private let done = DispatchSemaphore(value: 0)
    private var body: Data?
    private static let limit = 8 << 20

    private init(port: Int, csrf: String) {
        self.port = port
        self.csrf = csrf
    }

    static func connect() -> AntigravityHub? {
        let directory = Paths.home + "/.gemini/antigravity/daemon"
        let fm = FileManager.default
        guard let names = try? fm.contentsOfDirectory(atPath: directory) else { return nil }
        for name in names where name.hasPrefix("hub_") && name.hasSuffix(".json") {
            let path = directory + "/" + name
            var info = stat()
            guard lstat(path, &info) == 0, info.st_uid == getuid(), (info.st_mode & S_IFMT) == S_IFREG,
                  info.st_mode & 0o077 == 0, info.st_size < 4096,
                  let record = json(fm.contents(atPath: path)), record["subclientType"] as? String == "hub",
                  let port = record["httpPort"] as? Int, (1...65535).contains(port), name == "hub_\(port).json",
                  let pid = record["pid"] as? Int32, pid > 0,
                  let csrf = record["csrfToken"] as? String, !csrf.isEmpty, csrf.utf8.allSatisfy({ (33...126).contains($0) }),
                  ownsListener(pid, port) else { continue }
            return AntigravityHub(port: port, csrf: csrf)
        }
        return nil
    }

    // A stale daemon record may point at a port that has since been reused.
    private static func ownsListener(_ pid: Int32, _ port: Int) -> Bool {
        var path = [CChar](repeating: 0, count: 4096)
        guard proc_pidpath(pid, &path, UInt32(path.count)) > 0,
              String(cString: path).hasSuffix("/Antigravity.app/Contents/Resources/bin/language_server") else { return false }
        let size = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, nil, 0)
        guard size > 0 else { return false }
        let stride = MemoryLayout<proc_fdinfo>.stride
        var fds = [proc_fdinfo](repeating: proc_fdinfo(), count: Int(size) / stride + 8)
        let bytes = fds.withUnsafeMutableBytes { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, $0.baseAddress, Int32($0.count)) }
        guard bytes > 0 else { return false }
        for fd in fds.prefix(Int(bytes) / stride) where fd.proc_fdtype == PROX_FDTYPE_SOCKET {
            var socket = socket_fdinfo()
            let length = Int32(MemoryLayout<socket_fdinfo>.size)
            guard proc_pidfdinfo(pid, fd.proc_fd, PROC_PIDFDSOCKETINFO, &socket, length) == length,
                  socket.psi.soi_kind == SOCKINFO_TCP, socket.psi.soi_family == AF_INET else { continue }
            let tcp = socket.psi.soi_proto.pri_tcp
            if tcp.tcpsi_state == TSI_S_LISTEN, tcp.tcpsi_ini.insi_lport == UInt16(port).bigEndian,
               tcp.tcpsi_ini.insi_laddr.ina_46.i46a_addr4.s_addr == INADDR_LOOPBACK.bigEndian { return true }
        }
        return false
    }

    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.httpCookieStorage = nil
        config.urlCredentialStorage = nil
        config.connectionProxyDictionary = [:]
        config.timeoutIntervalForResource = 2
        return URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }()

    func close() { session.invalidateAndCancel() }

    func summaries() -> JSON? {
        request("GetAllCascadeTrajectories", [:])?["trajectorySummaries"] as? JSON
    }

    func generations(_ id: String) -> [JSON]? {
        request("GetCascadeTrajectoryGeneratorMetadata", ["cascadeId": id])?["generatorMetadata"] as? [JSON]
    }

    // Only the token queue initiates requests, one at a time. Discard each raw reply immediately.
    private func request(_ method: String, _ arguments: JSON) -> JSON? {
        let url = URL(string: "http://127.0.0.1:\(port)/exa.language_server_pb.LanguageServerService/" + method)!
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.httpBody = try? JSONSerialization.data(withJSONObject: arguments)
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("1", forHTTPHeaderField: "Connect-Protocol-Version")
        request.setValue(csrf, forHTTPHeaderField: "X-Codeium-Csrf-Token")
        session.dataTask(with: request).resume()
        done.wait()
        defer { body = nil }
        return json(body)
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) { completionHandler(nil) }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        guard (response as? HTTPURLResponse)?.statusCode == 200, response.expectedContentLength <= Self.limit else {
            completionHandler(.cancel)
            return
        }
        body = Data()
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard (body?.count ?? 0) + data.count <= Self.limit else { dataTask.cancel(); return }
        body?.append(data)
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if error != nil { body = nil }
        done.signal()
    }
}
