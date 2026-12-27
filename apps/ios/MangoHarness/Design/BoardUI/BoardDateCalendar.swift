import HarnessPresentation
import HarnessProtocol
import SwiftUI

/// Native SwiftUI port of BoardUI's `DateCalendar`
/// (`components/base/date-picker/date-calendar.tsx` and `shared.tsx`), matching
/// `apps/desktop/src/ui/date_calendar.rs`.
struct BoardDateCalendar: View {
    let year: Int
    let month: Int
    let lang: String
    let selectedDays: Set<Int>
    let clampedDays: Set<Int>
    let unavailableDays: Set<Int>
    let today: (year: Int, month: Int, day: Int)?
    let showToday: Bool
    let fullWidth: Bool
    let bare: Bool
    let onPrevMonth: (() -> Void)?
    let onNextMonth: (() -> Void)?
    let onToggleDay: (Int) -> Void

    init(
        year: Int,
        month: Int,
        lang: String,
        selectedDays: Set<Int>,
        clampedDays: Set<Int> = [],
        unavailableDays: Set<Int> = [],
        today: (year: Int, month: Int, day: Int)? = nil,
        showToday: Bool = true,
        fullWidth: Bool = true,
        bare: Bool = false,
        onPrevMonth: (() -> Void)? = nil,
        onNextMonth: (() -> Void)? = nil,
        onToggleDay: @escaping (Int) -> Void
    ) {
        self.year = year
        self.month = max(1, min(12, month))
        self.lang = lang
        self.selectedDays = selectedDays
        self.clampedDays = clampedDays
        self.unavailableDays = unavailableDays
        self.today = today
        self.showToday = showToday
        self.fullWidth = fullWidth
        self.bare = bare
        self.onPrevMonth = onPrevMonth
        self.onNextMonth = onNextMonth
        self.onToggleDay = onToggleDay
    }

    var body: some View {
        let cellSize: CGFloat = fullWidth ? 36 : 32
        let colSpacing: CGFloat = fullWidth ? 0 : 12
        let rowSpacing: CGFloat = fullWidth ? 8 : 12
        let weekdays = Self.weekdayHeaders(lang: lang)
        let daysTotal = Agents.TaskSchedule.daysInMonth(year: year, month: month)
        let leading = Self.leadingBlanks(lang: lang, year: year, month: month)
        let totalSlots = leading + daysTotal
        let weeks = (totalSlots + 6) / 7
        let columns = Array(
            repeating: fullWidth
                ? GridItem(.flexible(), spacing: colSpacing)
                : GridItem(.fixed(cellSize), spacing: colSpacing),
            count: 7
        )

        let content = VStack(spacing: 16) {
            HStack {
                if let onPrevMonth {
                    Button(action: onPrevMonth) {
                        BoardChevron16(direction: .left)
                            .foregroundStyle(Board.textSecondary)
                            .frame(width: 32, height: 32)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Previous month")
                } else {
                    Color.clear.frame(width: 32, height: 32)
                }

                Spacer(minLength: 4)
                Text(verbatim: "\(Self.monthName(month, lang: lang)) \(year)")
                    .boardFont(.bodyMedium)
                    .foregroundStyle(Board.textPrimary)
                Spacer(minLength: 4)

                if let onNextMonth {
                    Button(action: onNextMonth) {
                        BoardChevron16(direction: .right)
                            .foregroundStyle(Board.textSecondary)
                            .frame(width: 32, height: 32)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Next month")
                } else {
                    Color.clear.frame(width: 32, height: 32)
                }
            }

            VStack(spacing: rowSpacing) {
                LazyVGrid(columns: columns, spacing: rowSpacing) {
                    ForEach(Array(weekdays.enumerated()), id: \.offset) { _, label in
                        Text(verbatim: label)
                            .boardFont(.bodyMedium)
                            .foregroundStyle(Board.textSecondary)
                            .frame(maxWidth: fullWidth ? .infinity : cellSize)
                            .frame(height: 24)
                    }
                }

                LazyVGrid(columns: columns, spacing: rowSpacing) {
                    ForEach(0..<(weeks * 7), id: \.self) { slot in
                        if slot < leading || slot >= totalSlots {
                            Color.clear
                                .frame(maxWidth: fullWidth ? .infinity : cellSize)
                                .frame(height: cellSize)
                                .accessibilityHidden(true)
                        } else {
                            let day = slot - leading + 1
                            let selected = selectedDays.contains(day)
                            let clamped = !selected && clampedDays.contains(day)
                            let unavailable = unavailableDays.contains(day)
                            let isToday =
                                showToday
                                && today.map { $0.year == year && $0.month == month && $0.day == day }
                                    ?? false

                            Button {
                                guard !unavailable else { return }
                                onToggleDay(day)
                            } label: {
                                ZStack {
                                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                                        .fill(
                                            selected
                                                ? Board.dateRangeEdgeBackground
                                                : (clamped ? Board.dateRangeBackground : .clear)
                                        )
                                        .frame(width: cellSize, height: cellSize)

                                    Text(verbatim: "\(day)")
                                        .boardFont(.bodyMedium)
                                        .monospacedDigit()
                                        .foregroundStyle(
                                            unavailable ? Board.textTertiary : Board.textPrimary
                                        )
                                        .strikethrough(unavailable, color: Board.textTertiary)

                                    if isToday {
                                        Circle()
                                            .fill(selected ? Board.textPrimary : Board.accent500)
                                            .frame(width: 4, height: 4)
                                            .padding(.bottom, 3)
                                            .frame(
                                                width: cellSize, height: cellSize,
                                                alignment: .bottom
                                            )
                                    }
                                }
                                .frame(maxWidth: fullWidth ? .infinity : cellSize)
                                .frame(height: cellSize)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(unavailable)
                            .accessibilityLabel(Text(verbatim: "\(day)"))
                            .accessibilityAddTraits(selected ? .isSelected : [])
                        }
                    }
                }
            }
        }

        if bare {
            content
                .frame(maxWidth: fullWidth ? .infinity : 296)
        } else {
            content
                .padding(15)
                .frame(maxWidth: fullWidth ? .infinity : 326)
                .background(
                    Board.backgroundPrimaryDefault,
                    in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                )
                .boardShadow(.xs)
        }
    }

    static func shiftMonth(year: Int, month: Int, delta: Int) -> (year: Int, month: Int) {
        let total = year * 12 + (max(1, min(12, month)) - 1) + delta
        let q = total / 12
        let r = total % 12
        let nextYear = r < 0 ? q - 1 : q
        let nextMonth = (r < 0 ? r + 12 : r) + 1
        return (nextYear, nextMonth)
    }

    private static func leadingBlanks(lang: String, year: Int, month: Int) -> Int {
        let y = year - (month <= 2 ? 1 : 0)
        let era = y >= 0 ? y / 400 : (y - 399) / 400
        let yoe = y - era * 400
        let doy = (153 * (month > 2 ? month - 3 : month + 9) + 2) / 5
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        let daysSinceEpoch = era * 146_097 + doe - 719_468
        let r = (daysSinceEpoch + 3) % 7
        let monBased = r < 0 ? r + 7 : r
        return lang == "es" ? monBased : (monBased + 1) % 7
    }

    private static func weekdayHeaders(lang: String) -> [String] {
        lang == "es"
            ? ["Lu", "Ma", "Mi", "Ju", "Vi", "Sá", "Do"]
            : ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
    }

    private static func monthName(_ month: Int, lang: String) -> String {
        let en = [
            "January", "February", "March", "April", "May", "June",
            "July", "August", "September", "October", "November", "December",
        ]
        let es = [
            "Enero", "Febrero", "Marzo", "Abril", "Mayo", "Junio",
            "Julio", "Agosto", "Septiembre", "Octubre", "Noviembre", "Diciembre",
        ]
        let idx = max(0, min(11, month - 1))
        return lang == "es" ? es[idx] : en[idx]
    }
}

/// Exact 16×16 stroke-2 round-capped month-nav chevron from BoardUI `shared.tsx`.
nonisolated private struct BoardChevron16Shape: Shape {
    enum Direction: Sendable { case left, right }
    let direction: Direction

    func path(in rect: CGRect) -> Path {
        let sx = rect.width / 16
        let sy = rect.height / 16
        var path = Path()
        switch direction {
        case .left:
            path.move(to: CGPoint(x: rect.minX + 9 * sx, y: rect.minY + 4 * sy))
            path.addLine(to: CGPoint(x: rect.minX + 5.7 * sx, y: rect.minY + 7.3 * sy))
            path.addQuadCurve(
                to: CGPoint(x: rect.minX + 5.7 * sx, y: rect.minY + 8.7 * sy),
                control: CGPoint(x: rect.minX + 5.0 * sx, y: rect.minY + 8.0 * sy))
            path.addLine(to: CGPoint(x: rect.minX + 9 * sx, y: rect.minY + 12 * sy))
        case .right:
            path.move(to: CGPoint(x: rect.minX + 7 * sx, y: rect.minY + 4 * sy))
            path.addLine(to: CGPoint(x: rect.minX + 10.3 * sx, y: rect.minY + 7.3 * sy))
            path.addQuadCurve(
                to: CGPoint(x: rect.minX + 10.3 * sx, y: rect.minY + 8.7 * sy),
                control: CGPoint(x: rect.minX + 11.0 * sx, y: rect.minY + 8.0 * sy))
            path.addLine(to: CGPoint(x: rect.minX + 7 * sx, y: rect.minY + 12 * sy))
        }
        return path
    }
}

private struct BoardChevron16: View {
    let direction: BoardChevron16Shape.Direction

    var body: some View {
        BoardChevron16Shape(direction: direction)
            .stroke(
                style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round)
            )
            .frame(width: 16, height: 16)
    }
}
