# Why a new chat starts with another agent than the one used last, or why
# the composer suggests another: the plan usage the status bar last read.
# $agent is an agent's name, such as Claude; $percent is how much of its
# tightest limit is used; $time is a countdown such as 2h 10m.
chat-pick-spent = { $agent } достиг лимита
chat-pick-spent-resets = { $agent } достиг лимита до сброса через { $time }
chat-pick-tight = { $agent } использован на { $percent }%
chat-pick-tight-resets = { $agent } использован на { $percent }%, сброс через { $time }
chat-pick-running-out = { $agent } использован на { $percent }% и исчерпается через { $time } при таком темпе
# The composer, after the Agent button started another agent; $why is one
# of the reasons above.
chat-pick-started-instead = Запущено с { $agent }: { $why }
chat-pick-switch = Переключиться на { $other }
chat-pick-disable = Больше не предлагать
# The composer's Agent button, under the agent picked while a turn runs:
# the chat switches to it once the turn ends.
chat-pick-next-prompt = следующий запрос
chat-pick-next-prompt-hint = { $agent } со следующего запроса, когда ход завершится
