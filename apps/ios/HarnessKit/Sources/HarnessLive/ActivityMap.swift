import CoreGraphics

struct ActivityMap {
    static let columns = 36
    static let rows = 21
    private static let threshold = 6

    private var last: [UInt8] = []

    mutating func change(to cells: [UInt8]) -> CGPoint? {
        defer { last = cells }
        guard last.count == cells.count else { return nil }
        let changed = cells.indices.filter {
            abs(Int(cells[$0]) - Int(last[$0])) >= Self.threshold
        }
        guard changed.count < cells.count / 2 else { return nil }
        let (columns, rows) = (changed.map { $0 % Self.columns }, changed.map { $0 / Self.columns })
        guard let left = columns.min(), let right = columns.max(), let top = rows.min(),
            let bottom = rows.max()
        else { return nil }
        return CGPoint(
            x: Double(left + right + 1) / 2 / Double(Self.columns),
            y: Double(top + bottom + 1) / 2 / Double(Self.rows))
    }
}
