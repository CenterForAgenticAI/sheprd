# The line above the first prompt of a chat a GitHub webhook started.

# $trigger is the automation trigger's name, such as main-ci.
chat-webhook-name = Webhook { $trigger }
chat-webhook-ci-failed = CI failed
chat-webhook-ci-passed = CI passed
# $what is what happened, such as "CI failed"; $branch is a Git branch.
chat-webhook-on-branch = { $what } on { $branch }
chat-webhook-run = Run #{ $run }
