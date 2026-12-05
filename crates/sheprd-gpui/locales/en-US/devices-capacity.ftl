# The Capacity panel of the Devices overview: each device's CPU and memory
# over the last 24 hours to 90 days, and whether it needs replacing. A "busy
# peak" is the level a half hour stayed under but for its briefest spikes.

devices-capacity-title = Capacity
devices-capacity-layout-table = Table
devices-capacity-layout-lines = Lines
devices-capacity-layout-heatmap = Heatmap
# The range picker: the last 24 hours, 7 days, 30 days and 90 days.
devices-capacity-range-day = 24h
devices-capacity-range-week = 7d
devices-capacity-range-month = 30d
devices-capacity-range-quarter = 90d
# What one bar, point or cell covers. $unit is minutes, hours or days.
devices-capacity-step = { $unit ->
        [minutes] Each step is { $count } minutes · busy peak
        [hours] { $count ->
            [one] Each step is an hour · busy peak
           *[other] Each step is { $count } hours · busy peak
        }
       *[days] { $count ->
            [one] Each step is a day · busy peak
           *[other] Each step is { $count } days · busy peak
        }
    }
devices-capacity-cpu = CPU
devices-capacity-memory = Memory
# Short labels before a heatmap's CPU and memory strips.
devices-capacity-cpu-short = CPU
devices-capacity-memory-short = MEM
# The left end of the time axis; the right end says "now".
devices-capacity-axis-start = { $range ->
        [day] 24 hours ago
        [week] 7 days ago
        [month] 30 days ago
       *[quarter] 90 days ago
    }

# A device's verdict.
devices-capacity-verdict-collecting = Collecting
devices-capacity-verdict-headroom = Headroom
devices-capacity-verdict-tight = Getting tight
devices-capacity-verdict-upgrade = Time to upgrade
# Why. $metric is cpu or memory.
devices-capacity-reason-collecting = { $days ->
        [0] Nothing recorded yet
        [one] One day recorded so far
       *[other] { $days } days recorded so far
    }
devices-capacity-reason-full = { $metric ->
        [memory] Memory at 90% or more on { $days } of { $of } days
       *[cpu] CPU at 90% or more on { $days } of { $of } days
    }
devices-capacity-reason-filling = { $metric ->
        [memory] { $months ->
            [one] Memory full in about a month at this pace
           *[other] Memory full in about { $months } months at this pace
        }
       *[cpu] { $months ->
            [one] CPU full in about a month at this pace
           *[other] CPU full in about { $months } months at this pace
        }
    }
devices-capacity-reason-steady = { $metric ->
        [memory] Memory busy, but not climbing
       *[cpu] CPU busy, but not climbing
    }
devices-capacity-reason-room = Plenty of room

# The heatmap's color key.
devices-capacity-legend-low = Under 65%
devices-capacity-legend-mid = 65–85%
devices-capacity-legend-high = Over 85%
devices-capacity-legend-none = Not recorded
devices-capacity-empty = No device has CPU and memory recorded yet. Sheprd records them while it runs.
devices-capacity-off = Recording is off (record_capacity = false). The panel shows what was saved.
