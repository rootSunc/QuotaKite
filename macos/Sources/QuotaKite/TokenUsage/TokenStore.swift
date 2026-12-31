import Foundation

/// One tab-separated record per line. Not JSON: coding thousands of positions creates many small objects whose memory isn't returned after they are freed, about 7MB
extension TokenStats {
    private static let header = "quotakite-tokens 1"

    /// Returns nil if the file is missing or incomplete. Counting from scratch is better than losing positions and counting twice
    init?(path: String) {
        guard let file = fopen(path, "r") else { return nil }
        var line: UnsafeMutablePointer<CChar>?, capacity = 0
        defer { free(line); fclose(file) }
        func next() -> [Substring]? {
            let length = getline(&line, &capacity, file)
            guard length > 0, let line, line[length - 1] == 10 else { return nil }
            line[length - 1] = 0
            return String(cString: line).split(separator: "\t", omittingEmptySubsequences: false)
        }
        guard let format = next(), format == [Self.header[...]] || format == ["quotabar-tokens 1"] else { return nil }
        while let part = next() {
            if part == ["end"] { return }
            if part.count == 5, part[0] == "day", let new = Int(part[3]), let cached = Int(part[4]) {
                days[String(part[1]), default: [:]][String(part[2])] = Tokens(new: new, cached: cached)
            } else if part.count == 5, part[0] == "gemini" {
                if gemini == nil { gemini = [:] }
                gemini?[String(part[1])] = GeminiCheckpoint(day: String(part[2]), revision: String(part[3]),
                                                           replies: Set(part[4].split(separator: ",").map(String.init)))
            } else if part.count == 2, part[0] == "officialAt", let time = Double(part[1]) {
                officialAt = Date(timeIntervalSinceReferenceDate: time)
            } else if part.count == 4, part[0] == "official", let new = Int(part[2]), let cached = Int(part[3]) {
                official = (official ?? [:]).merging([String(part[1]): Tokens(new: new, cached: cached)]) { $1 }
            } else if part.count == 8, part[0] == "log", let offset = UInt64(part[2]), let modified = Double(part[3]), let new = Int(part[5]), let cached = Int(part[6]) {
                files[String(part[1])] = Cursor(offset: offset, modified: Date(timeIntervalSinceReferenceDate: modified), at: Double(part[4]).map(Date.init(timeIntervalSinceReferenceDate:)),
                                                key: part[7].isEmpty ? nil : String(part[7]), tokens: Tokens(new: new, cached: cached))
            } else { return nil }
        }
        return nil
    }

    /// Writes a temporary file, then renames it. Readable only by the user
    @discardableResult func save(to path: String) -> Bool {
        let temp = path + ".tmp"
        try? FileManager.default.createDirectory(atPath: (path as NSString).deletingLastPathComponent, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        unlink(temp)
        let descriptor = open(temp, O_WRONLY | O_CREAT | O_EXCL, 0o600)
        guard descriptor >= 0 else { return false }
        guard let file = fdopen(descriptor, "w") else { close(descriptor); unlink(temp); return false }
        fputs(Self.header + "\n", file)
        for (day, values) in days {
            for (provider, tokens) in values { fputs("day\t\(day)\t\(provider)\t\(tokens.new)\t\(tokens.cached)\n", file) }
        }
        for (id, checkpoint) in gemini ?? [:] {
            fputs("gemini\t\(id)\t\(checkpoint.day)\t\(checkpoint.revision)\t\(checkpoint.replies.joined(separator: ","))\n", file)
        }
        if let officialAt { fputs("officialAt\t\(officialAt.timeIntervalSinceReferenceDate)\n", file) }
        for (day, tokens) in official ?? [:] { fputs("official\t\(day)\t\(tokens.new)\t\(tokens.cached)\n", file) }
        for (id, cursor) in files {
            // Times use Date's own reference date, because converting to 1970 loses precision. Keys come from logs; one containing a separator is dropped, which at worst counts one request twice
            let key = cursor.key.flatMap { key in key.utf8.contains { $0 == 0 || $0 == 9 || $0 == 10 } ? nil : key } ?? ""
            fputs("log\t\(id)\t\(cursor.offset)\t\(cursor.modified.timeIntervalSinceReferenceDate)\t\(cursor.at.map { "\($0.timeIntervalSinceReferenceDate)" } ?? "")\t\(cursor.tokens.new)\t\(cursor.tokens.cached)\t\(key)\n", file)
        }
        fputs("end\n", file)
        let failed = ferror(file) != 0
        guard fclose(file) == 0, !failed, rename(temp, path) == 0 else { unlink(temp); return false }
        return true
    }
}
