import Foundation

extension DemoData {
    /// A made-up load history for a demo computer, steady from one call to
    /// the next: Studio works through the day with memory running high, the
    /// laptop idles. Nil for any other computer.
    public static func loadHistory(of device: String, range: LoadHistory.Range, now: Date = .now) -> LoadHistory? {
        let busy: Double
        switch device {
        case studio.device: busy = 1
        case laptop.device: busy = 0.35
        default: return nil
        }
        let step = switch range {
        case .day: 30
        case .week: 240
        case .month: 1440
        case .quarter: 2880
        }
        let total = switch range {
        case .day: 1440
        case .week: 7 * 1440
        case .month: 30 * 1440
        case .quarter: 90 * 1440
        }
        let count = (total + step - 1) / step
        let stepSeconds = Double(step * 60)
        let last = (now.timeIntervalSince1970 / stepSeconds).rounded(.down)
        var cpu: [Int?] = []
        var memory: [Int?] = []
        for slot in 0..<count {
            let index = last - Double(count - 1 - slot)
            // Busier in the afternoon; memory creeps up over the weeks.
            let hour = (index * stepSeconds / 3600).truncatingRemainder(dividingBy: 24)
            let daytime = (sin((hour - 9) / 24 * 2 * .pi) + 1) / 2
            let noise = Double(Int(index * 7919) % 17) / 17
            let creep = Double(slot) / Double(count)
            cpu.append(Int((15 + 60 * daytime * busy + 15 * noise * busy).rounded()))
            memory.append(Int((35 + 40 * busy + 10 * creep * busy + 6 * noise).rounded()))
        }
        // The computer was off for a while two thirds of the way in.
        let gap = count * 2 / 3
        cpu[gap] = nil
        memory[gap] = nil
        return LoadHistory(stepMinutes: step, endMs: Int64((last + 1) * stepSeconds * 1000), cpu: cpu, memory: memory)
    }
}
