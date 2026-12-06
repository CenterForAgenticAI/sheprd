# The Usage section's Machines page: each device's CPU and memory over the
# last 24 hours to 90 days, and whether it needs replacing. A "busy
# peak" is the level a half hour stayed under but for its briefest spikes.

usage-machines-layout-table = Table
usage-machines-layout-lines = Lines
usage-machines-layout-heatmap = Heatmap
# The range picker: the last 24 hours, 7 days, 30 days and 90 days.
usage-machines-range-day = 24h
usage-machines-range-week = 7d
usage-machines-range-month = 30d
usage-machines-range-quarter = 90d
# What one bar, point or cell covers. $unit is minutes, hours or days.
usage-machines-step = { $unit ->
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
usage-machines-cpu = CPU
usage-machines-memory = Memory
# Short labels before a heatmap's CPU and memory strips.
usage-machines-cpu-short = CPU
usage-machines-memory-short = MEM
# The left end of the time axis; the right end says "now".
usage-machines-axis-start = { $range ->
        [day] 24 hours ago
        [week] 7 days ago
        [month] 30 days ago
       *[quarter] 90 days ago
    }

# A device's verdict.
usage-machines-verdict-collecting = Collecting
usage-machines-verdict-headroom = Headroom
usage-machines-verdict-tight = Getting tight
usage-machines-verdict-upgrade = Time to upgrade
# Why. $metric is cpu or memory.
usage-machines-reason-collecting = { $days ->
        [0] Nothing recorded yet
        [one] One day recorded so far
       *[other] { $days } days recorded so far
    }
usage-machines-reason-full = { $metric ->
        [memory] Memory at 90% or more on { $days } of { $of } days
       *[cpu] CPU at 90% or more on { $days } of { $of } days
    }
usage-machines-reason-filling = { $metric ->
        [memory] { $months ->
            [one] Memory full in about a month at this pace
           *[other] Memory full in about { $months } months at this pace
        }
       *[cpu] { $months ->
            [one] CPU full in about a month at this pace
           *[other] CPU full in about { $months } months at this pace
        }
    }
usage-machines-reason-steady = { $metric ->
        [memory] Memory busy, but not climbing
       *[cpu] CPU busy, but not climbing
    }
usage-machines-reason-room = Plenty of room

# The heatmap's color key.
usage-machines-legend-low = Under 65%
usage-machines-legend-mid = 65–85%
usage-machines-legend-high = Over 85%
usage-machines-legend-none = Not recorded
usage-machines-empty = No device has CPU and memory recorded yet. Sheprd records them while it runs.
usage-machines-off = Recording is off (record_capacity = false). The panel shows what was saved.
