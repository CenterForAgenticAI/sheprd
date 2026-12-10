# The Usage section's Cost and Tokens pages: the tokens agents used over a
# span, read from their session files, and what that would cost at API
# prices. $range is 24h, 7d, 30d or 90d as written.

usage-activity-all-machines = All machines
usage-activity-updating = Updating…
usage-activity-loading = Reading token usage…
usage-activity-error = Could not read token usage: { $error }
usage-activity-empty = No token usage in this span yet. Sheprd reads it from Claude Code, Codex, Pi and omp session files on this computer and the machines it connects to.
usage-activity-cost = Estimated cost
usage-activity-processed = Processed tokens
# Under the headline total.
usage-activity-across = Across { $sessions ->
        [one] one session
       *[other] { $sessions } sessions
    } · { $machines ->
        [one] one machine
       *[other] { $machines } machines
    }
# The change from the span before. $direction is up or down; $percent is a whole number.
usage-activity-change = { $direction ->
        [up] ▲
       *[down] ▼
    } { $percent }% vs previous { $range }
usage-activity-no-previous = Nothing in the previous { $range }
# The chart's title. $bucket is hour or day; $metric is cost or tokens.
usage-activity-chart = { $bucket ->
        [hour] { $metric ->
            [cost] Hourly cost
           *[tokens] Hourly processed tokens
        }
       *[day] { $metric ->
            [cost] Daily cost
           *[tokens] Daily processed tokens
        }
    }
usage-activity-providers = Providers
# Under an agent: its part of the whole, then the other measure ($other is a cost or "N tokens").
usage-activity-share = { $percent } of { $metric ->
        [cost] cost
       *[tokens] tokens
    } · { $other }
usage-activity-share-tokens = { $tokens } tokens
usage-activity-unpriced-value = unpriced
usage-activity-totals = Totals
# $bucket is hour or day.
usage-activity-per-active = { $tokens } per active { $bucket ->
        [hour] hour
       *[day] day
    }
usage-activity-savings = Cache savings
# What cache reads saved, as a multiple of what was paid.
usage-activity-savings-times = { $times }× the estimated cost
usage-activity-cached = Cached input
usage-activity-cached-share = { $percent } of input
usage-activity-uncached = Uncached input
usage-activity-written = { $tokens } written to cache
usage-activity-output = Output
usage-activity-reasoning = incl. { $tokens } reasoning
usage-activity-unpriced = Unpriced
usage-activity-unpriced-note = of tokens, models without a known price
usage-activity-cost-section = Cost
usage-activity-by-type = By type
usage-activity-type-input = Input
usage-activity-type-cache-read = Cache read
usage-activity-type-cache-write = Cache write
usage-activity-type-output = Output
usage-activity-by-speed = By speed
usage-activity-speed-standard = Standard
usage-activity-speed-fast = Fast
usage-activity-fast-premium = { $cost } fast premium
usage-activity-models = By model
usage-activity-machines = By machine
usage-activity-projects = By project
usage-activity-sessions = Heaviest sessions
usage-activity-untitled = Untitled session
usage-activity-no-project = No folder
usage-activity-note = Cost is estimated at API prices from each reply's model and token types; plans don't bill this way.
