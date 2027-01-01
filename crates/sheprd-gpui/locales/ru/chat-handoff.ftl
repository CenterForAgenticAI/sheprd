# The divider where another agent took over a chat's conversation.
# $agent is the agent that took over, such as "Codex"; $kept and $omitted
# count transcript entries.

# It never saw the conversation and was handed it.
chat-handoff-fresh = Продолжено в { $agent }: { $kept ->
    [one] передана { $kept } запись
    [few] переданы { $kept } записи
   *[other] передано { $kept } записей
}
# It went back to its own earlier session and was handed what it missed.
chat-handoff-resumed = Возврат к { $agent }: { $kept ->
    [one] передана { $kept } новая запись
    [few] переданы { $kept } новые записи
   *[other] передано { $kept } новых записей
}
# Added after either line when entries did not fit.
chat-handoff-omitted = { $line }, { $omitted } пропущено из-за длины

chat-handoff-once = { $model } на один запрос · { $given }
chat-handoff-once-prompt = только запрос
chat-handoff-once-short = краткая передача
chat-handoff-once-full = весь разговор
chat-handoff-once-back = Снова { $model }
chat-handoff-once-queued = { $model }, один раз
