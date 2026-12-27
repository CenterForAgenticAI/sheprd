# What a delivery did. $run is a run's number.
automations-delivery-started = Started run #{ $run }
automations-delivery-started-late = Started run #{ $run }, late
automations-delivery-accepted = Accepted, no run of its own
automations-delivery-nudged = Refreshed pull requests
automations-delivery-ping = GitHub's test delivery
automations-delivery-stale = Skipped: too old
automations-delivery-duplicate = Skipped: came before
automations-delivery-skipped = Skipped
automations-delivery-skipped-event = Skipped: not an event the script asks for
automations-delivery-skipped-fork = Skipped: from a fork
# $field is what the script checks, such as branch; $value is what came.
automations-delivery-skipped-value = Skipped: { $field } is { $value }
automations-delivery-skipped-missing = Skipped: { $field } does not match
automations-delivery-field-branch = branch
automations-delivery-field-conclusion = conclusion
automations-delivery-field-action = action
automations-delivery-requested = Asked GitHub to send it again
automations-delivery-unsigned = Refused: wrong signature
automations-delivery-not-github = Refused: not sent by GitHub
automations-delivery-too-many = Refused: too many at once
automations-delivery-no-addresses = Refused: GitHub's addresses not known yet
# $status is an HTTP status code, such as 200.
automations-delivery-other = Answered { $status }
automations-delivery-no-event = unknown
# An opened delivery's details.
automations-delivery-branch = branch { $branch }
automations-delivery-answered = answered { $status }
automations-delivery-late = asked for again after an outage
automations-delivery-open-run = Open run #{ $run }
