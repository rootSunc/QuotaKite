import Foundation

func terminalReplay(_ root: String) throws {
    let source = json(try Data(contentsOf: URL(fileURLWithPath: "benches/fixtures/terminal.json")))!
    let commands = (source["commands"] as! [JSON]).map { item -> [Any] in
        let args = item["args"] as! [String]
        let provider = TerminalAgent.provider(item["name"] as! String, args)
        let env = item["env"] as? [String:String] ?? [:]
        return [provider?.rawValue.lowercased() ?? "", provider.map { Handoff.eligible($0, arguments: args, environment: env) } ?? false]
    }
    let encoder = JSONEncoder()
    var output: [Any] = []
    let point = Handoff.Checkpoint(id: "main", path: "log", explicitLimit: true)
    var turn: SessionTurn?
    for item in source["steps"] as! [JSON] {
        let v = item["data"] as? JSON ?? [:]
        let last = turn?.token
        switch item["name"] as! String {
        case "clear": turn = nil
        case "claude": turn = SessionTurn.claude(v, cwd: "/project", previous: turn)
        case "codex": turn = SessionTurn.codex(v, root: point, previous: turn)
        case "tail": turn = CopilotFailure.completion(turn!, tail: Data((item["data"] as! String).utf8))
        case let name: turn = SessionTurn.agent(name, event: v, cwd: "/project", previous: turn)
        }
        if let turn {
            var value = json(try encoder.encode(turn))!
            value["token"] = last == turn.token
            output.append(value)
        } else { output.append(NSNull()) }
    }
    let folder = LiveSession.Directory(root: root)
    let accounts = ["a","b"].map { Account(provider: .claude, id: $0, label: "", home: $0, isCurrent: $0 == "a") }
    var settings = Settings()
    settings.terminalAccounts = Set(accounts.map(\.key))
    let option = folder.options(settings: settings, accounts: accounts).first!
    precondition(folder.perform(option))
    let session = option.session
    folder.publish(.init(token: session.token, provider: .claude, source: session.source,
                         project: "native", pid: session.pid, busy: false))
    let marker = try JSONDecoder().decode(SessionTurn.self, from: Data(contentsOf: URL(fileURLWithPath: root + "/marker")))
    let result: JSON = ["commands": commands, "steps": output, "marker": json(try encoder.encode(marker))!,
                        "wrapper": ShellIntegration.block(binary: "/app/it's here")]
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: result))
}
