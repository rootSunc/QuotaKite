import Foundation

// Reproduce Terminal.run's waitpid/sleep cadence with a child blocked on stdin.
func poll(_ dir: String) {
    var child: pid_t = 0
    var argv = [strdup(CommandLine.arguments[0]), strdup("--fixture"), nil]
    defer { argv.forEach { free($0) } }
    precondition(posix_spawn(&child, CommandLine.arguments[0], nil, nil, &argv, environ) == 0)
    var status: Int32 = 0, checks = 0
    var previous: UInt64?
    print("ready")
    while waitpid(child, &status, WNOHANG) == 0 {
        Thread.sleep(forTimeInterval: 0.3)
        checks += 1
        if let text = try? String(contentsOfFile: dir + "/turn", encoding: .utf8),
           let id = UInt64(text), previous != id {
            print("turn", id, checks)
            checks = 0
            previous = id
        }
    }
    precondition(status == 0)
}
