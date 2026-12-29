# The Usage section's Machines page: each device's CPU and memory over the
# last 24 hours to 90 days, and whether it needs replacing. A "busy
# peak" is the level a half hour stayed under but for its briefest spikes.

# Over each device's agents, CPU and memory, below the devices.
usage-machines-history = Each machine over time
usage-machines-layout-table = Table
usage-machines-layout-lines = Lines
usage-machines-layout-heatmap = Heatmap
# The range picker: the last 24 hours, 7 days, 30 days and 90 days.
usage-machines-range-hour = 1h
usage-machines-range-six-hours = 6h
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
usage-machines-step-minute = Each step is a minute · busy peak
usage-machines-cpu = CPU
usage-machines-memory = Memory
# Short labels before a heatmap's CPU and memory strips.
usage-machines-cpu-short = CPU
usage-machines-memory-short = MEM
# Every device's agents, over the range picked.
usage-machines-fleet = Agents on every machine
# $working and $waiting are times such as "12.5 h", added up over agents.
usage-machines-fleet-summary = { $working } worked · { $waiting } waiting for you · { $machines ->
        [one] { $machines } machine
       *[other] { $machines } machines
    }
# The step under the pointer. $when is a time or a day.
usage-machines-fleet-step = { $when } · up to { $working } working · up to { $waiting } waiting for you
usage-machines-fleet-step-none = { $when } · nothing recorded
usage-machines-waiting = Waiting for you
usage-machines-spent-minutes = { $count } min
usage-machines-spent-hours = { $hours } h
# A device's own agents, and why it has none to show.
usage-machines-agents = Agents
# The last read failed, so the chart is an earlier one.
usage-machines-agents-stale = Agents · not updated
usage-machines-agents-peak = Agents · up to { $peak } at once
usage-machines-agents-outdated = Update Sheprd here to see its agents
usage-machines-agents-unrecorded = Turn on or restart remote control here to record its agents
# The device was added by the path of a socket, so its computer is unknown.
usage-machines-agents-unidentified = No agent history for a device reached by a socket path
usage-machines-agents-failed = Its agent history could not be read
# The left end of the time axis; the right end says "now".
usage-machines-axis-hour = 1 hour ago
usage-machines-axis-six-hours = 6 hours ago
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
usage-machines-reading = Asking each machine for its history…
usage-machines-empty = No device has CPU and memory recorded yet. Sheprd records them while it runs.
usage-machines-off = Recording is off (record_capacity = false). The panel shows what was saved.
